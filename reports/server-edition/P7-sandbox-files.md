# P7 — Uploads, images, code runner

- Files: `/api/v1/files/upload` raw or JSON base64 (25 MiB), metadata GET,
  delete admin-only; existing extraction/OCR/text tooling retained.
- Images: `/api/v1/images/analyze` uses vision model (or `/api/vision/ocr`),
  `/images/models` lists vision capability, `/images/generate` returns 422
  `UNSUPPORTED_CAPABILITY` with a clear reason (8 GB cannot host a local
  diffusion model alongside chat).
- Code runner: `/api/v1/code/run` and `/api/v1/code/test` use bubblewrap
  (`--unshare-all`, read-only system mounts, private /tmp, uid/gid 65534,
  ulimits, timeout, 512 KiB output cap). Languages: Python, Bash, JavaScript/
  Node, C, C++, Rust. If bwrap is absent the API returns Unsupported and never
  executes on the host.
- Test mode supports stdin/expected-output cases and safe ZIP project extraction
  (path traversal/absolute paths rejected, 500 files / 20 MiB limits); detected
  project test commands run inside bubblewrap.
- Jobs persisted to `/var/lib/komaros/code-jobs`; `GET /api/v1/code/jobs/{id}`.
- Tests: API auth/validation; Windows test host has no bwrap so host-execution
  refusal is verified; Linux sandbox execution is exercised by CI/QEMU tests
  where bubblewrap exists.
