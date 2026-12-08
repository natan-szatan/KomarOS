use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use komaros_core::error::Result;
use komaros_core::permissions::AccessLevel;
use serde::{Deserialize, Serialize};

use crate::brain::{extract_json, Brain};
use crate::roles;
use crate::skills::{self, Skill};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRequest {
    pub task: String,
    #[serde(default)]
    pub session: String,
    #[serde(default)]
    pub model: String,
    /// Restrict which agents may run. Empty means the whole roster.
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default = "default_level")]
    pub level: AccessLevel,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub run_tests: bool,
    #[serde(default = "default_steps")]
    pub max_steps: usize,
    #[serde(default = "default_true")]
    pub use_skills: bool,
    #[serde(default = "default_true")]
    pub enable_review: bool,
}

fn default_level() -> AccessLevel {
    AccessLevel::User
}

fn default_steps() -> usize {
    6
}

fn default_true() -> bool {
    true
}

impl TaskRequest {
    pub fn new(task: impl Into<String>) -> Self {
        Self {
            task: task.into(),
            session: String::new(),
            model: String::new(),
            agents: vec![],
            level: AccessLevel::User,
            workspace: None,
            run_tests: false,
            max_steps: 6,
            use_skills: true,
            enable_review: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    pub index: usize,
    pub title: String,
    pub agent: String,
    pub instruction: String,
    #[serde(default)]
    pub depends_on: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub index: usize,
    pub title: String,
    pub agent: String,
    pub output: String,
    pub model: String,
    pub backend: String,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageReport {
    pub stage: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskReport {
    pub task: String,
    pub model: String,
    pub plan_source: String,
    pub plan: Vec<PlanStep>,
    pub steps: Vec<StepResult>,
    pub synthesis: String,
    pub stages: Vec<StageReport>,
    pub warnings: Vec<String>,
    pub skills_used: Vec<String>,
    pub tests: Option<komaros_code::TestRun>,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub duration_ms: u64,
}

impl TaskReport {
    /// A compact text form for the chat transcript and the job output.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.synthesis);
        out.push_str("\n\n---\n");
        out.push_str(&format!(
            "Plan ({}): {} step(s)\n",
            self.plan_source,
            self.plan.len()
        ));
        for step in &self.plan {
            out.push_str(&format!(
                "{}. [{}] {} â€” {}\n",
                step.index + 1,
                step.agent,
                step.title,
                step.instruction
            ));
        }
        out.push_str("\nQuality gates:\n");
        for stage in &self.stages {
            out.push_str(&format!(
                "- {}: {} ({})\n",
                stage.stage, stage.status, stage.detail
            ));
        }
        if let Some(tests) = &self.tests {
            out.push_str(&format!(
                "\nTests: {} ({}) in {} ms\n",
                if tests.success { "passed" } else { "failed" },
                tests.command,
                tests.duration_ms
            ));
        }
        if !self.warnings.is_empty() {
            out.push_str("\nWarnings:\n");
            for w in &self.warnings {
                out.push_str(&format!("- {w}\n"));
            }
        }
        out
    }
}

pub trait ProgressSink: Send + Sync {
    fn stage(&self, stage: &str, status: &str, detail: &str);
    fn progress(&self, value: f32, stage: &str);
}

#[derive(Default)]
pub struct NoopSink;

impl ProgressSink for NoopSink {
    fn stage(&self, _stage: &str, _status: &str, _detail: &str) {}
    fn progress(&self, _value: f32, _stage: &str) {}
}

pub struct Orchestrator {
    brain: Arc<dyn Brain>,
    skills: Vec<Skill>,
    rules: String,
    sink: Arc<dyn ProgressSink>,
    max_parallel: usize,
    require_review_for_code: bool,
    max_skill_chars: usize,
}

impl Orchestrator {
    pub fn new(brain: Arc<dyn Brain>) -> Self {
        Self {
            brain,
            skills: vec![],
            rules: String::new(),
            sink: Arc::new(NoopSink),
            max_parallel: 4,
            require_review_for_code: true,
            max_skill_chars: 6000,
        }
    }

    pub fn with_skills(mut self, skills: Vec<Skill>) -> Self {
        self.skills = skills;
        self
    }

    pub fn with_rules(mut self, rules: impl Into<String>) -> Self {
        self.rules = rules.into();
        self
    }

    pub fn with_sink(mut self, sink: Arc<dyn ProgressSink>) -> Self {
        self.sink = sink;
        self
    }

    pub fn with_parallelism(mut self, n: usize) -> Self {
        self.max_parallel = n.clamp(1, 8);
        self
    }

    pub async fn run(&self, request: TaskRequest) -> Result<TaskReport> {
        let started = Instant::now();
        let allowed: Vec<String> = if request.agents.is_empty() {
            roles::default_agents()
                .into_iter()
                .map(|a| a.name)
                .collect()
        } else {
            request.agents.clone()
        };
        let mut warnings = vec![];
        let mut stages = vec![];
        self.sink.progress(0.05, "plan");

        let (mut plan, source) = self.plan(&request, &allowed).await;
        if source != "model" {
            warnings.push(
                "the planner did not return a valid JSON plan; a single-step heuristic plan was used"
                    .into(),
            );
        }
        let cap = request.max_steps.clamp(1, 12);
        if plan.len() > cap {
            plan.truncate(cap);
            warnings.push(format!("plan truncated to {cap} steps"));
        }
        stages.push(StageReport {
            stage: "plan".into(),
            status: if plan.is_empty() { "failed" } else { "ok" }.into(),
            detail: format!("{} step(s), source={source}", plan.len()),
        });
        self.sink
            .stage("plan", "ok", &format!("{} steps", plan.len()));
        self.sink.progress(0.15, "plan");

        let mut results: Vec<StepResult> = vec![];
        let mut completed: BTreeSet<usize> = BTreeSet::new();
        let mut skills_used: BTreeSet<String> = BTreeSet::new();
        let mut pending: Vec<PlanStep> = plan.clone();

        while !pending.is_empty() {
            let mut ready: Vec<PlanStep> = vec![];
            let mut blocked = vec![];
            for step in pending.drain(..) {
                if step.depends_on.iter().all(|d| completed.contains(d)) {
                    ready.push(step);
                } else {
                    blocked.push(step);
                }
            }
            if ready.is_empty() {
                warnings.push(
                    "the plan contains unsatisfiable dependencies; remaining steps were skipped"
                        .into(),
                );
                break;
            }
            let leftover: Vec<PlanStep> = if ready.len() > self.max_parallel {
                ready.split_off(self.max_parallel)
            } else {
                vec![]
            };
            let mut skipped = blocked;
            skipped.extend(leftover);
            skipped.extend(pending.drain(..));
            pending = skipped;

            let futures = {
                let request_ref = &request;
                let results_ref = &results;
                ready.into_iter().map(move |step| async move {
                    let result = self.run_step(request_ref, &step, results_ref).await;
                    (step, result)
                })
            };
            let wave = futures_util::future::join_all(futures).await;
            for (step, result) in wave {
                match result {
                    Ok((mut result, used)) => {
                        for skill in used {
                            skills_used.insert(skill);
                        }
                        result.index = step.index;
                        if let Some(err) = &result.error {
                            warnings.push(format!(
                                "step {} ({}): {}",
                                step.index + 1,
                                step.agent,
                                err
                            ));
                        }
                        completed.insert(step.index);
                        results.push(result);
                    }
                    Err(e) => {
                        warnings.push(format!("step {} failed: {e}", step.index + 1));
                        completed.insert(step.index);
                        results.push(StepResult {
                            index: step.index,
                            title: step.title.clone(),
                            agent: step.agent.clone(),
                            output: String::new(),
                            model: request.model.clone(),
                            backend: String::new(),
                            prompt_tokens: 0,
                            completion_tokens: 0,
                            duration_ms: 0,
                            error: Some(e.to_string()),
                        });
                    }
                }
            }
            let done = results.len() as f32 / plan.len().max(1) as f32;
            self.sink.progress(0.15 + done * 0.55, "execute");
            self.sink
                .stage("execute", "ok", &format!("{} step(s) done", results.len()));
        }
        results.sort_by_key(|r| r.index);

        let code_work = results
            .iter()
            .any(|r| matches!(r.agent.as_str(), "coder" | "tester" | "debugger"));
        let mut review_note = String::new();
        if request.enable_review && self.require_review_for_code && code_work {
            self.sink.progress(0.75, "review");
            let reviewer =
                roles::find("reviewer").unwrap_or_else(|| roles::default_agents()[0].clone());
            let combined = results
                .iter()
                .map(|r| format!("### {} ({})\n{}", r.title, r.agent, r.output))
                .collect::<Vec<_>>()
                .join("\n\n");
            let user = format!(
                "Task:\n{}\n\nWork produced by the team:\n{}\n\nReview it. List concrete defects and missing tests, or state clearly that you found none. Do not rewrite the code.",
                request.task, combined
            );
            match self
                .brain
                .chat(&request.model, &reviewer.system_prompt, &user, false)
                .await
            {
                Ok(reply) => {
                    review_note = reply.text;
                    stages.push(StageReport {
                        stage: "review".into(),
                        status: "ok".into(),
                        detail: format!("reviewer produced {} chars", review_note.len()),
                    });
                }
                Err(e) => {
                    warnings.push(format!("review step failed: {e}"));
                    stages.push(StageReport {
                        stage: "review".into(),
                        status: "failed".into(),
                        detail: e.to_string(),
                    });
                }
            }
        } else {
            stages.push(StageReport {
                stage: "review".into(),
                status: "skipped".into(),
                detail: "no code-producing step, or review disabled".into(),
            });
        }
        self.sink.progress(0.85, "verify");

        let mut test_run = None;
        if request.run_tests {
            match &request.workspace {
                None => {
                    warnings
                        .push("run_tests requested without a workspace; no tests were run".into());
                    stages.push(StageReport {
                        stage: "verify".into(),
                        status: "skipped".into(),
                        detail: "no workspace provided".into(),
                    });
                }
                Some(workspace) => {
                    let root = std::path::Path::new(workspace);
                    let plans = komaros_code::testrun::detect(root);
                    match plans.iter().find(|p| p.available) {
                        Some(plan) => match komaros_code::testrun::run(root, &plan.kind, 900).await
                        {
                            Ok(run) => {
                                stages.push(StageReport {
                                    stage: "verify".into(),
                                    status: if run.success { "ok" } else { "failed" }.into(),
                                    detail: format!(
                                        "{} Â· {} passed / {} failed",
                                        run.command,
                                        run.passed
                                            .map(|p| p.to_string())
                                            .unwrap_or_else(|| "?".into()),
                                        run.failed
                                            .map(|p| p.to_string())
                                            .unwrap_or_else(|| "?".into())
                                    ),
                                });
                                if !run.success {
                                    warnings.push("tests failed; the task is not verified".into());
                                }
                                test_run = Some(run);
                            }
                            Err(e) => {
                                warnings.push(format!("could not run tests: {e}"));
                                stages.push(StageReport {
                                    stage: "verify".into(),
                                    status: "failed".into(),
                                    detail: e.to_string(),
                                });
                            }
                        },
                        None => {
                            warnings.push(
                                "no supported test runner was detected in the workspace".into(),
                            );
                            stages.push(StageReport {
                                stage: "verify".into(),
                                status: "skipped".into(),
                                detail: "no test runner detected".into(),
                            });
                        }
                    }
                }
            }
        } else {
            stages.push(StageReport {
                stage: "verify".into(),
                status: "skipped".into(),
                detail: "tests were not requested; the result is unverified".into(),
            });
        }

        self.sink.progress(0.92, "report");
        let mut synthesis = self.synthesise(&request, &results, &review_note).await;
        if synthesis.trim().is_empty() {
            synthesis = results
                .iter()
                .map(|r| r.output.clone())
                .collect::<Vec<_>>()
                .join("\n\n");
        }
        if !review_note.trim().is_empty() {
            synthesis.push_str("\n\n## Review\n");
            synthesis.push_str(&review_note);
        }
        stages.push(StageReport {
            stage: "report".into(),
            status: "ok".into(),
            detail: format!("{} chars", synthesis.len()),
        });

        let prompt_tokens = results.iter().map(|r| r.prompt_tokens).sum::<u32>() + 0;
        let completion_tokens = results.iter().map(|r| r.completion_tokens).sum::<u32>();
        self.sink.progress(1.0, "report");
        self.sink.stage("report", "ok", "done");

        Ok(TaskReport {
            task: request.task.clone(),
            model: request.model.clone(),
            plan_source: source,
            plan,
            steps: results,
            synthesis,
            stages,
            warnings,
            skills_used: skills_used.into_iter().collect(),
            tests: test_run,
            prompt_tokens,
            completion_tokens,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    async fn run_step(
        &self,
        request: &TaskRequest,
        step: &PlanStep,
        previous: &[StepResult],
    ) -> Result<(StepResult, Vec<String>)> {
        let agent = roles::find(&step.agent)
            .or_else(|| roles::find(&roles::heuristic_agent(&step.instruction)))
            .unwrap_or_else(|| roles::default_agents()[0].clone());
        let mut system = agent.system_prompt.clone();
        if agent.level > request.level {
            system.push_str(&format!(
                "\nNote: this agent normally has {} rights, but the caller granted only {}. Do not claim privileged actions.",
                agent.level, request.level
            ));
        }
        let mut used_skills = vec![];
        if request.use_skills && !self.skills.is_empty() {
            let picked = skills::select(&self.skills, &step.instruction, 3);
            let mut block = String::new();
            for (skill, score) in picked {
                if block.len() + skill.body.len() > self.max_skill_chars {
                    break;
                }
                used_skills.push(skill.name.clone());
                block.push_str(&format!(
                    "\n\n### Skill: {} (relevance {})\n{}\n",
                    skill.name, score, skill.body
                ));
            }
            if !block.is_empty() {
                system.push_str("\n\nRelevant procedures from installed skills:");
                system.push_str(&block);
            }
        }
        if !self.rules.is_empty() {
            system.push_str("\n\nProject rules:\n");
            system.push_str(&self.rules[..self.rules.len().min(4000)]);
        }
        let context = if previous.is_empty() {
            String::new()
        } else {
            let mut ctx = String::from("\n\nResults from earlier steps:\n");
            for r in previous.iter().rev().take(3) {
                ctx.push_str(&format!(
                    "\n[{} Â· {}]\n{}\n",
                    r.agent,
                    r.title,
                    r.output.chars().take(1500).collect::<String>()
                ));
            }
            ctx
        };
        let user = format!(
            "Overall task:\n{}\n\nYour step ({}): {}\n{}",
            request.task, step.title, step.instruction, context
        );
        let started = Instant::now();
        match self.brain.chat(&request.model, &system, &user, false).await {
            Ok(reply) => Ok((
                StepResult {
                    index: step.index,
                    title: step.title.clone(),
                    agent: agent.name.clone(),
                    output: reply.text,
                    model: reply.model,
                    backend: reply.backend,
                    prompt_tokens: reply.prompt_tokens,
                    completion_tokens: reply.completion_tokens,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error: None,
                },
                used_skills,
            )),
            Err(e) => Ok((
                StepResult {
                    index: step.index,
                    title: step.title.clone(),
                    agent: agent.name.clone(),
                    output: String::new(),
                    model: request.model.clone(),
                    backend: String::new(),
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    duration_ms: started.elapsed().as_millis() as u64,
                    error: Some(e.to_string()),
                },
                used_skills,
            )),
        }
    }

    async fn plan(&self, request: &TaskRequest, allowed: &[String]) -> (Vec<PlanStep>, String) {
        let planner = roles::find("planner").unwrap();
        let agent_list = allowed.join(", ");
        let user = format!(
            "Task:\n{}\n\nReturn ONLY JSON of the form:\n\
             {{\"steps\":[{{\"title\":\"short title\",\"agent\":\"one of: {}\",\"instruction\":\"what this agent must do\",\"depends_on\":[]}}]}}\n\
             Rules: at most {} steps, no step for trivial conversation, indices in depends_on refer to earlier steps (0-based). \
             Use 'coder' only when code must be produced, 'tester' when tests must be run, 'reviewer' only for review.",
            request.task,
            agent_list,
            request.max_steps.clamp(1, 12)
        );
        if let Ok(reply) = self
            .brain
            .chat(&request.model, &planner.system_prompt, &user, true)
            .await
        {
            if let Some(value) = extract_json(&reply.text) {
                if let Some(steps) = value.get("steps").and_then(|s| s.as_array()) {
                    let mut plan = vec![];
                    for (i, step) in steps
                        .iter()
                        .enumerate()
                        .take(request.max_steps.clamp(1, 12))
                    {
                        let agent = step
                            .get("agent")
                            .and_then(|a| a.as_str())
                            .unwrap_or("main")
                            .to_string();
                        let agent = if allowed.iter().any(|a| a == &agent) {
                            agent
                        } else {
                            roles::heuristic_agent(
                                step.get("instruction")
                                    .and_then(|i| i.as_str())
                                    .unwrap_or(""),
                            )
                        };
                        let instruction = step
                            .get("instruction")
                            .and_then(|i| i.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if instruction.is_empty() {
                            continue;
                        }
                        let depends_on = step
                            .get("depends_on")
                            .and_then(|d| d.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_u64().map(|n| n as usize))
                                    .filter(|n| *n < i)
                                    .collect()
                            })
                            .unwrap_or_default();
                        plan.push(PlanStep {
                            index: i,
                            title: step
                                .get("title")
                                .and_then(|t| t.as_str())
                                .unwrap_or("step")
                                .chars()
                                .take(80)
                                .collect(),
                            agent,
                            instruction,
                            depends_on,
                        });
                    }
                    if !plan.is_empty() {
                        for (i, step) in plan.iter_mut().enumerate() {
                            step.index = i;
                        }
                        return (plan, "model".into());
                    }
                }
            }
        }
        (self.heuristic_plan(request, allowed), "heuristic".into())
    }

    fn heuristic_plan(&self, request: &TaskRequest, allowed: &[String]) -> Vec<PlanStep> {
        let mut agent = roles::heuristic_agent(&request.task);
        if !allowed.iter().any(|a| a == &agent) {
            agent = allowed.first().cloned().unwrap_or_else(|| "main".into());
        }
        let mut plan = vec![PlanStep {
            index: 0,
            title: "Handle the task".into(),
            agent: agent.clone(),
            instruction: request.task.clone(),
            depends_on: vec![],
        }];
        if agent != "main" && allowed.iter().any(|a| a == "main") {
            plan.push(PlanStep {
                index: 1,
                title: "Summarise for the user".into(),
                agent: "main".into(),
                instruction: format!(
                    "Summarise the specialist result for this task:\n{}",
                    request.task
                ),
                depends_on: vec![0],
            });
        }
        plan
    }

    async fn synthesise(
        &self,
        request: &TaskRequest,
        results: &[StepResult],
        review: &str,
    ) -> String {
        if results.is_empty() {
            return String::new();
        }
        if results.len() == 1 && review.trim().is_empty() {
            return results[0].output.clone();
        }
        let main = roles::find("main").unwrap();
        let combined = results
            .iter()
            .map(|r| format!("### {} ({})\n{}", r.title, r.agent, r.output))
            .collect::<Vec<_>>()
            .join("\n\n");
        let user = format!(
            "Task:\n{}\n\nTeam output:\n{}\n\nReview notes:\n{}\n\nWrite the final answer for the user. Be concise, state what was actually done and what remains unverified.",
            request.task, combined, review
        );
        match self
            .brain
            .chat(&request.model, &main.system_prompt, &user, false)
            .await
        {
            Ok(reply) => reply.text,
            Err(_) => combined,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::ScriptedBrain;

    #[tokio::test]
    async fn model_plan_runs_steps_in_order() {
        let brain = Arc::new(ScriptedBrain::new(vec![
            r#"{"steps":[{"title":"Analyse","agent":"architect","instruction":"analyse the design"},{"title":"Check","agent":"reviewer","instruction":"review it","depends_on":[0]}]}"#.into(),
            "analysis output".into(),
            "review output".into(),
            "final answer".into(),
        ]));
        let orchestrator = Orchestrator::new(brain.clone()).with_parallelism(2);
        let report = orchestrator
            .run(TaskRequest::new("analyse the design"))
            .await
            .unwrap();
        assert_eq!(report.plan_source, "model");
        assert_eq!(report.steps.len(), 2);
        assert_eq!(report.plan[1].depends_on, vec![0]);
        assert!(report.synthesis.contains("final answer"));
        let stages: Vec<&str> = report.stages.iter().map(|s| s.stage.as_str()).collect();
        assert!(stages.contains(&"plan"));
        assert!(stages.contains(&"verify"));
    }

    #[tokio::test]
    async fn invalid_plan_falls_back_to_heuristic() {
        let brain = Arc::new(ScriptedBrain::new(vec![
            "I cannot produce JSON".into(),
            "tests analysed".into(),
            "summary from main".into(),
            "final answer".into(),
        ]));
        let orchestrator = Orchestrator::new(brain);
        let report = orchestrator
            .run(TaskRequest::new("run the cargo tests"))
            .await
            .unwrap();
        assert_eq!(report.plan_source, "heuristic");
        assert_eq!(report.plan.len(), 2); // tester + main summary
        assert!(report.warnings.iter().any(|w| w.contains("heuristic")));
        assert!(report
            .steps
            .iter()
            .any(|s| s.output.contains("tests analysed")));
        assert!(report.synthesis.contains("final answer"));
    }

    #[tokio::test]
    async fn review_is_skipped_for_chat_tasks() {
        let brain = Arc::new(ScriptedBrain::new(vec![
            r#"{"steps":[{"title":"Answer","agent":"main","instruction":"answer"}]}"#.into(),
            "the answer".into(),
        ]));
        let report = Orchestrator::new(brain)
            .run(TaskRequest::new("hello"))
            .await
            .unwrap();
        let review = report.stages.iter().find(|s| s.stage == "review").unwrap();
        assert_eq!(review.status, "skipped");
        assert_eq!(report.synthesis, "the answer");
    }

    #[tokio::test]
    async fn tests_are_not_claimed_without_a_workspace() {
        let brain = Arc::new(ScriptedBrain::new(vec![
            r#"{"steps":[{"title":"Code","agent":"coder","instruction":"write code"}]}"#.into(),
            "patch".into(),
            "review says fine".into(),
            "final".into(),
        ]));
        let mut request = TaskRequest::new("implement a function");
        request.run_tests = true;
        let report = Orchestrator::new(brain).run(request).await.unwrap();
        let verify = report.stages.iter().find(|s| s.stage == "verify").unwrap();
        assert_eq!(verify.status, "skipped");
        assert!(report.tests.is_none());
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("without a workspace")));
    }

    #[tokio::test]
    async fn skills_are_selected_for_the_step() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir.path().join("repomap");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: repomap\ndescription: map repository architecture\n---\nUse four lanes.",
        )
        .unwrap();
        let skills = skills::discover(dir.path()).unwrap();
        let brain = Arc::new(ScriptedBrain::new(vec![
            r#"{"steps":[{"title":"Map","agent":"architect","instruction":"map the repository architecture"}]}"#.into(),
            "map done".into(),
        ]));
        let report = Orchestrator::new(brain.clone())
            .with_skills(skills)
            .run(TaskRequest::new("map the repository architecture"))
            .await
            .unwrap();
        assert_eq!(report.skills_used, vec!["repomap".to_string()]);
        let calls = brain.calls();
        assert!(calls[1].0.contains("Use four lanes"));
    }

    #[tokio::test]
    async fn reports_are_markdown() {
        let brain = Arc::new(ScriptedBrain::new(vec![
            r#"{"steps":[{"title":"A","agent":"main","instruction":"do it"}]}"#.into(),
            "ok".into(),
        ]));
        let report = Orchestrator::new(brain)
            .run(TaskRequest::new("do it"))
            .await
            .unwrap();
        let md = report.to_markdown();
        assert!(md.contains("Quality gates"));
        assert!(md.contains("step(s)"));
    }

    #[test]
    fn role_lookup_used_by_the_orchestrator() {
        assert!(roles::find("planner").is_some());
        assert!(roles::is_known_role("coder"));
    }
}
