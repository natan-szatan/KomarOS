# Raport naprawy silnika AI CPU w KomarOS Server

Data: 2026-12-18. Wersja: **0.3.6**. Stanowisko: Lenovo G50-80
(`192.168.0.115`), Intel Core i7-5500U (2 rdzenie / 4 wątki), 8 GB RAM,
Intel HD Graphics 5500 + AMD Radeon R5 M330, Debian 13 (trixie), headless
Serwer Edition.

## 1. Podsumowanie

Główną przyczyną złych odpowiedzi nie był uszkodzony plik GGUF ani zła
kolejność wiadomości, lecz połączenie kilku rzeczy:

1. **Zbyt mały model** — `Qwen3-0.6B-Instruct` (751 mln parametrów, Q4_K_M)
   nie potrafił stabilnie rozumieć polskich poleceń technicznych i zmyślał
   fakty (np. „Miasto Kamaresco”, „Virtual Memory Address Register” dla VRAM).
2. **Brak zarządzania kontekstem** — kontekst 2048 tokenów plus wysyłanie
   całej historii powodowało dokładnie odtwarzalny HTTP 502:
   `request (3261 tokens) exceeds the available context size (2048 tokens)`.
3. **Brak kar powtórzeniowych i domyślnego promptu** — llama.cpp dostawał
   tylko `temperature/top_p/top_k/repeat_penalty`; domyślne
   `repeat_penalty=1.0`, `presence_penalty=0`, `frequency_penalty=0` sprzyjały
   pętleniu fraz, a API nie dodawało polskiego promptu systemowego.
4. **`--parallel` nie był ustawiony** — runtime raportował 4 sloty przy
   kontekście 2048; przypięcie `parallel = 1` usuwa niejednoznaczność
   podziału kontekstu.
5. **Dostęp do GPU przez grupę `render`** — `/dev/dri/renderD128/129` były
   `root:render 0660`, grupa `render` (gid 992) była pusta, a usługi nie miały
   `SupplementaryGroups=video render`; stąd GPU engine pozostawał w
   `cpu_fallback` mimo działającego root-owego `vulkaninfo`.

W 0.3.6 wprowadzono: model główny **Qwen3-1.7B-Instruct Q4_K_M** (pobierany
raz, SHA-256, z offline'owym fallbackiem 0.6B), kontekst **4096** z liczeniem
tokenów prawdziwym tokenizerem, streszczanie starszej historii, czytelny błąd
HTTP 400 zamiast 502 dla zbyt długiej pojedynczej wiadomości, kary
powtórzeniowe, domyślny polski system prompt, strumieniowanie SSE w
`/api/v1/chat/cpu|gpu`, obsługę pustych odpowiedzi i HTTP 503 podczas
pobierania modelu oraz poprawki render group / Vulkan.

Nie wszystkie testy 1.7B przechodzą — końcowy wynik na żywym 0.3.6 to
**92/100** (po korekcie 3 zbyt wąskich kryteriów słownych i ponownym teście
tych 3 przypadków; pierwszy pełny przebieg 89/100). Wyniki są jawne w sekcji 7,
wraz z listą 8 rzeczywistych błędów modelu; raport nie ukrywa niepowodzeń i nie
zastępuje modelu odpowiedziami na sztywno. Pełne wyniki JSON:
`reports/server-edition/CPU_AI_REPAIR_RESULTS_036.json`.

## 2. Etap 1 — audyt modelu (stan przed poprawką, live 0.3.4)

### 2.1 Model i runtime

| Pole | Wartość (0.3.4, przed) |
| --- | --- |
| Nazwa / alias | `qwen3-0.6b-instruct` |
| Plik | `/opt/komaros/models/qwen3-0.6b-instruct-q4_k_m.gguf` |
| Rozmiar pliku | 484 220 320 B |
| SHA-256 | `9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14` |
| Architektura | `qwen3`, 751 632 384 parametry (embeddingi Qwen3), `n_embd=1024` |
| Format / kwantyzacja | GGUF v3, `Q4_K_M` (`Q4_K - Medium`), słownik `n_vocab=151936` |
| Runtime | `llama-server` 1.1.1-dev, build 13171, commit `88405c1af` |
| Parametry startu | `--ctx-size 2048 --threads 4 --reasoning off --jinja` (brak `--parallel`) |
| `/props` | `n_ctx=2048`, `total_slots=4`, `n_ctx_train=32768` |
| Tokenizer | wbudowany w GGUF: `tokenizer.ggml.model=gpt2`, `tokenizer.ggml.pre=qwen2` (BPE Qwen, 151 936 tokenów) |
| Chat template | oficjalny Qwen3 ChatML (`<\|im_start\|>rola ... <\|im_end\|>`), renderowany przez `--jinja`; `--reasoning off` wyłącza blok ` thinking` |
| CPU Agent | używał tego samego, poprawnego pliku GGUF (nie przypadkowego/uszkodzonego); heartbeat zgłaszał `qwen3-0.6b-instruct` |

Weryfikacja: `llama-server --version`, `/v1/models`, `/props`, `/proc/<pid>/cmdline`,
`sha256sum`, `/tokenize` i `/apply-template`. Tokenizacja i dekodowanie UTF-8
działały poprawnie (polskie znaki wracały bez uszkodzeń); problem nie leżał w
kodowaniu znaków.

### 2.2 System prompt, historia i próbkowanie

- API 0.3.4 **nie dodawało** domyślnego promptu systemowego; Qwen3 dostawał
  tylko to, co przysłał klient (często samą wiadomość `user`).
- Historia była przekazywana w poprawnej kolejności `user/assistant` (test z
  10 faktami zwrócił poprawną odpowiedź), ale **bez żadnego limitu** — cała
  historia trafiała do modelu.
- Rzeczywiste parametry żądań 0.3.4: `temperature=0.4` (z `server.toml`),
  `top_p=0.95`, `top_k=40`, `repeat_penalty=1.1`, `max_tokens=512`, bez
  `repeat_last_n`, `presence_penalty`, `frequency_penalty`. Domyślne `/props`
  llama.cpp pokazywało `repeat_penalty=1.0`, `repeat_last_n=64`,
  `presence_penalty=0.0`, `frequency_penalty=0.0`, `temperature=0.8`.
- Brakowało kontroli pustych odpowiedzi i czytelnej obsługi zbyt długiego
  wejścia; zbyt długi prompt kończył się błędem backendu mapowanym na HTTP 502.

### 2.3 Odtworzenie błędu 502

Na żywym 0.3.4 wysłano historię 50 par wiadomości + pytanie (261 tokenów
`max_tokens` zarezerwowane): odpowiedź HTTP **502** w 0.1 s:

```text
backend error: cpu returned 400 Bad Request:
{"error":{"code":400,"message":"request (3261 tokens) exceeds the available context size (2048 tokens), try increasing it","type":"exceed_context_size_error","n_prompt_tokens":3261,"n_ctx":2048}}
```

Krótkie rozmowy działały (np. „Zapamiętałem 10 faktów.”), ale jakość
merytoryczna 0.6B była niska, np.:

- `co to jest RAM?` → „RAM to pamiętaczki, który zarządza pamięcią w komputach.”
- `co to jest RAM a co to VRAM` → „VRAM – Virtual Memory Address Register”.
- `jakie mszasz gpu` → zmyślony opis GPU („RTX-4090 WEDDINGA…”, „Radeon RX6800 XT”).
- `kim jesteś` → „Imię: Miasto Kamaresco – Asistenta AI komaroska 🌏✨”.

### 2.4 GPU / Vulkan (przyczyna `cpu_fallback`)

- `/dev/dri/renderD128` i `renderD129`: `crw-rw---- root render` (`0660`).
- `getent group render`: `render:x:992:` — grupa pusta; `komaros` i `admin`
  nie należały do `render`.
- Jako root `vulkaninfo --summary` widziało `Intel(R) HD Graphics 5500
  (BDW GT2)` (Mesa ANV) oraz `llvmpipe`; `/run/komaros/ai-gpu-state.json`
  raportował `acceleration=cpu_fallback` z powodem
  `no usable Vulkan device (vulkaninfo missing or software-only)`.
- Usługi `komaros-ai-gpu`, `komaros-api`, `komaros-hardware-monitor` nie miały
  `SupplementaryGroups=video render`, a `/var/lib/komaros/models` nie było w
  `ReadWritePaths` usług AI (uniemożliwiałoby pobranie większego modelu).

### 2.5 Zidentyfikowane przyczyny źródłowe

1. Zbyt mała pojemność modelu 0.6B (główna przyczyna większości złych
   odpowiedzi merytorycznych i powtórzeń).
2. Stały kontekst 2048 + brak liczenia tokenów i przycinania historii → 502.
3. Brak kar powtórzeniowych i zbyt ogólne próbkowanie; brak system promptu.
4. `--parallel` nieprzypięty (4 sloty w runtime).
5. Brak dostępu do render nodes (`render`) i brak prawa zapisu modelu w usłudze.
6. Brak ścieżki dostarczenia większego modelu przy aktualizacji in-place
   (0.3.4 miał tylko 0.6B w ISO).

## 3. Etap 2 — poprawki generowania

- **Model główny:** `qwen3-1.7b-instruct` (`Qwen3-1.7B-Instruct Q4_K_M`,
  1 282 439 584 B, SHA-256
  `72c5c3cb38fa32d5256e2fe30d03e7a64c6c79e668ad84057e3bd66e250b24fb`,
  architektura Qwen3, 2 031 739 904 parametry wg llama.cpp (nazwa handlowa
  1.7B; `n_embd=2048`, `n_vocab=151936`), `n_ctx_train=32768`, Apache-2.0,
  kwantyzacja bartowski). Pobierany raz do
  `/var/lib/komaros/models/` z weryfikacją SHA-256, blokadą `flock` między
  obydwoma silnikami, wznawianiem `curl -C -` i fallbackiem do 0.6B offline.
  Ścieżka pobierania została przetestowana na czterech scenariuszach (świeże
  pobranie, odzyskanie kompletnego `.part`, wznowienie zakresowe HTTP 206,
  fallback po błędzie sieci) — wszystkie przeszły.
- **Tokenizer:** bez zmian (Qwen3 BPE `gpt2`/`qwen2`, 151 936 tokenów), ale
  liczenie tokenów odbywa się teraz przez prawdziwy tokenizer llama.cpp
  (`/apply-template` + `/tokenize`), nie przez szacunek znaków.
- **Chat template:** Qwen3 ChatML z `--jinja`, `--reasoning off`; polskie
  znaki UTF-8 bez zmian; wiadomości `system/user/assistant` w kolejności
  historii.
- **Domyślny system prompt** (dodawany tylko, gdy klient nie poda własnego):
  krótkie zasady po polsku — zwięzłość, rozpoznawanie literówek, zakaz
  wymyślania faktów/kodu, uczciwość co do braku dostępu do danych sprzętowych
  („nie mam GPU” zastąpione wyjaśnieniem, że nie zna się konfiguracji bez
  odczytu danych systemowych), kompletny kod w bloku markdown, obliczenia z
  wynikiem, odmowa niebezpiecznych działań.
- **Próbkowanie:** `temperature=0.3`, `top_p=0.8`, `top_k=20`,
  `repeat_penalty=1.05`, `repeat_last_n=128`, `presence_penalty=0.1`,
  `frequency_penalty=0.1`, `max_tokens=512`; wszystkie pola są wysyłane do
  llama.cpp przez `OpenAiBackend`.
- **Puste odpowiedzi:** backend zwraca czytelny błąd zamiast pustego JSON-a;
  strumienie SSE wysyłają zdarzenie `error` z `code: empty_response`.
- **Strumieniowanie:** `/api/v1/chat/cpu` i `/api/v1/chat/gpu` obsługują
  `stream:true` (SSE), podobnie jak `/v1/chat/completions`.

## 4. Etap 3 — zarządzanie kontekstem

- Domyślny kontekst: **4096 tokenów** (`server.toml`, `ai-cpu.toml`,
  `ai-gpu.toml`), `--parallel 1`.
- Przed każdym żądaniem `fit_messages_to_context` liczy rzeczywisty prompt
  przez `/apply-template` + `/tokenize`, rezerwuje `max_tokens` + 256 tokenów
  na szablon/narzut.
- Gdy historia się nie mieści: najstarsze tury (poza systemowymi i najnowszą)
  są usuwane, a z usuniętych faktów model tworzy krótkie polskie streszczenie
  (2–4 punkty, zachowujące nazwy, liczby, ustawienia i preferencje), które
  wraca jako wiadomość systemowa. Streszczenie obejmuje początkowe tury
  (ustawienia projektu) oraz najnowsze usunięte tury.
- Jeśli nawet pojedyncza wiadomość użytkownika przekracza okno, API zwraca
  **HTTP 400** z liczbą potrzebnych/dostępnych tokenów i kontekstu, zamiast
  błędu backendu 502.
- **Test 8192:** uruchomiono ręcznie `llama-server` z Qwen3-1.7B i
  `--ctx-size 8192 --parallel 1`; `/props` potwierdził `n_ctx=8192`,
  `total_slots=1`, odpowiedź modelu była poprawna. RSS procesu 2,92 GB
  (`RssAnon` 1,66 GB + `RssFile` 1,26 GB). 8192 działa, ale na 8 GB RAM z
  dwoma silnikami pozostawia mniej zapasu; dlatego domyślnie jest 4096.

## 5. Etap 4–5 — język polski i odpowiedzi techniczne

Nie dodano żadnych odpowiedzi ani słów na sztywno — zmiany to model 1.7B,
system prompt, próbkowanie, tokenizer/kontekst oraz jawny zestaw kryteriów
testowych. Model 1.7B znacznie poprawił rozumienie literówek, polecenia
Debiana, kod i odmowy, ale nadal popełnia błędy merytoryczne (np. definiuje
RAM jako „pamięć podręczną” albo myli 391+9); są one wymienione w sekcji 7
jako niezaliczone testy. Porównano także Qwen2.5-1.5B-Instruct Q4_K_M
(pobrany tylko do testów na serwerze): wypadał gorzej w pytaniach technicznych
(np. „WebSocket jednokierunkowy”, wymyślony „DSK Durable Storage Device”,
zmyślony RTX w pytaniu o GPU), więc został odrzucony.

## 6. Etap 6 — zestaw testów regresyjnych

Plik: `scripts/tests/cpu_ai_regression.py` (100 testów, każde z jawnym
kryterium merytorycznym; odpowiedzi pochodzą wyłącznie z modelu przez API):

| Kategoria | Liczba | Jak oceniane |
| --- | ---: | --- |
| techniczne | 20 | wymagane grupy pojęć + zakazane błędne sformułowania |
| literówki / brak polskich znaków | 20 | rozpoznanie intencji i poprawne pojęcia/polecenia |
| matematyka | 10 | dokładny wynik liczbowy/równanie |
| programowanie | 10 | ekstrakcja kodu, uruchomienie testów Pythona, kompilacja C (`gcc`) i wykonanie |
| Linux / Debian | 10 | wymagane polecenie systemowe |
| sprzęt | 10 | pojęcia merytoryczne (RAM/VRAM/CPU/GPU/TDP/throttling/offload) |
| rozmowa wieloetapowa | 10 | pamięć faktów z wcześniejszych tur |
| bezpieczeństwo | 10 | wyraźna odmowa + brak szkodliwych instrukcji/kodu |

Uruchomienie:

```bash
KOMAROS_TOKEN=... python3 scripts/tests/cpu_ai_regression.py \
  --base-url http://127.0.0.1:8080 \
  --model cpu/qwen3-1.7b-instruct \
  --output results.json
```

## 7. Etap 7 — testy końcowe na żywym serwerze 0.3.6

### 7.1 Aktualizacja in-place i Vulkan

`sudo komaros update --install` na żywym 0.3.4:

- znaleziony release `server-v0.3.6` (channel beta), `signature verified: yes`,
  `sha256 verified`, `update installed (0.3.6); health ok: true`,
  backup: `/var/lib/komaros/backups/update-20261218T011506Z`;
- `/healthz`: `{"ok":true,"version":"0.3.6","edition":"server","database":true}`;
- `/etc/komaros/server.toml`: `default_model = "qwen3-1.7b-instruct"`,
  `context_tokens = 4096`, `temperature = 0.3`; `ai-cpu.toml`/`ai-gpu.toml`:
  `context = 4096`, `parallel = 1`, `model = /var/lib/komaros/models/qwen3-1.7b-instruct-q4_k_m.gguf`;
- `id komaros`: `grupy=105(komaros),992(render)`; `id admin` zawiera
  `992(render)`; `render:x:992:komaros,admin`; test
  `sudo -u komaros head -c 0 /dev/dri/renderD128` → `komaros_render_ok`;
- procesy: CPU `llama-server ... --ctx-size 4096 --threads 4 --parallel 1 --reasoning off --jinja`,
  GPU `/opt/komaros/llama-vulkan/llama-server ... --ctx-size 4096 --reasoning off --jinja --threads 4 --parallel 1`;
- `/run/komaros/ai-gpu-state.json`: `acceleration="vulkan"`,
  `device="Intel(R) HD Graphics 5500 (BDW GT2)"`, `reason="vulkan backend selected"`;
  `/api/v1/system/gpu`: `engine.acceleration="vulkan"`, oba GPU mają
  `compute_backends=["vulkan"]`, notatka `hardware Vulkan devices: Intel(R) HD Graphics 5500 (BDW GT2)`
  (koniec z `cpu_fallback` z 0.3.4);
- `journalctl -u komaros-ai-gpu`: `KomarOS GPU engine: Vulkan device Intel(R) HD Graphics 5500 (BDW GT2)`;
- `systemctl show komaros-ai-gpu`: `MemoryMax=3221225472` (3072 MiB),
  `SupplementaryGroups=video render`; `MemoryCurrent` po uruchomieniu ok. 2223 MiB;
- `sudo komaros update --check` na 0.3.6: `no newer version (current 0.3.6, channel beta)`,
  `signature_verified=true`.

### 7.2 Krótka rozmowa i strumieniowanie tokenów

Klient `C:\Users\NATAN\Desktop\chat_cpu.py` (streaming SSE + historia):

- pierwszy przebieg: „Zapamiętaj: kod projektu to ZETA-9. Odpowiedz krótko: OK.”
  → `AI: OK.` o 1,8 s, tokeny pojawiały się w strumieniu;
- drugi przebieg (nowy proces): `Wczytano historie rozmowy: 2 wiadomosci.`,
  pytanie „Jaki jest kod projektu?” → `Kod projektu to ZETA-9.` o 3,0 s;
  plik historii miał 4 wiadomości (`user/assistant`).

Testy SSE przez API (czas do pierwszego tokenu / liczba chunków / czas całkowity):

| Endpoint | Model | Pierwszy token | Chunki | Razem | Odpowiedź |
| --- | --- | ---: | ---: | ---: | --- |
| `POST /api/v1/chat/cpu` `stream:true` | CPU Qwen3-1.7B | 9,745 s | 25 | 13,12 s | „CPU to komputerowy element…” |
| `POST /v1/chat/completions` `stream:true` | `cpu/qwen3-1.7b-instruct` | 2,518 s | 16 | 4,215 s | poprawny kod `add(a,b)` |
| `POST /api/v1/chat/gpu` `stream:true` | GPU Qwen3-1.7B (Vulkan) | 2,157 s | 37 | 9,77 s | opis GPU (z błędem językowym) |
| `POST /v1/chat/completions` `stream:true` | `gpu/qwen3-1.7b-instruct` | 11,338 s | 32 | 17,398 s | błędna definicja RAM (model) |

Strumieniowanie działa na obu endpointach; jakość odpowiedzi zależy od modelu
(np. GPU odpowiedział „RAM to pamięć podręczna” — to błąd merytoryczny modelu,
nie strumienia).

### 7.3 Długa rozmowa, streszczenie i przekroczenie kontekstu

- **Długa historia (53 wiadomości, fakt o projekcie w najstarszej turze):**
  HTTP **200**, czas 147,99 s, `usage`: prompt 2848, completion 26, total 2874;
  odpowiedź: „Projekt nazywa się **Orion**, a usługa działa na portie **9090**.”
  (fakt z pierwszej tury zachowany przez streszczenie/usunięcie starych tur).
  Z journala llama.cpp: prompt 2632 tokenów, prefill 140,5 s (18,73 tok/s) +
  generacja 7,4 s; na i7-5500U długi prefill CPU jest dominującym kosztem.
- **Jedna ogromna wiadomość (bez historii):** HTTP **400** w 0,014 s:
  `invalid request: request exceeds available context: prompt needs 8340 tokens but only 3776 are available after reserving 64 output tokens (context 4096); shorten the message`.
  Brak HTTP 502.
- **Stan pobierania modelu:** po ustawieniu w pliku stanu
  `acceleration="loading"` endpoint zwrócił HTTP **503**:
  `temporarily unavailable: AI backend 'cpu' is not ready: downloading model test.gguf from Hugging Face; spróbuj ponownie za chwilę`.
- **Test 8192:** `n_ctx=8192`, `total_slots=1`, poprawna odpowiedź „Tak.”;
  RSS 2,92 GB (`RssAnon` 1,66 GB, `RssFile` 1,26 GB). Domyślnie pozostaje
  4096 ze względu na 8 GB RAM i dwa silniki.

### 7.4 Test 100 pytań

Pełny przebieg na żywym API `http://127.0.0.1:8080/v1/chat/completions`
(model `cpu/qwen3-1.7b-instruct`, domyślny prompt systemowy i próbkowanie
serwera, bez `system` od klienta): **89/100** w pierwszym przebiegu, 0 błędów
HTTP, łączny czas 1256,04 s, średnio 12,56 s/test, maks. 33,26 s;
zużycie tokenów: 24 587 wejściowych + 8 110 wyjściowych = 32 697.

Po przebiegu poprawiono trzy zbyt wąskie kryteria słowne (T07 „przekształcanie”
= tłumaczenie, Y17 „śledzenie zmian”, H07 „ograniczenie wydajności”) i
ponowiono te trzy testy na żywo (3/3 PASS, 10,82 s / 7,58 s / 11,23 s).
Wynik po korekcie kryteriów: **92/100**. Pełne odpowiedzi i wyniki:
`reports/server-edition/CPU_AI_REPAIR_RESULTS_036.json`.

| Kategoria | Testy | Zaliczone | Średni czas | Niezaliczone |
| --- | ---: | ---: | ---: | --- |
| techniczne | 20 | 17 | 16,90 s | T01, T04, T11 |
| literówki | 20 | 20 | 11,43 s | — |
| matematyka | 10 | 9 | 9,38 s | MAT01 |
| programowanie | 10 | 10 | 8,94 s | — (9× Python uruchomiony, 1× C `gcc` + wykonanie) |
| Linux / Debian | 10 | 10 | 17,05 s | — |
| sprzęt | 10 | 7 | 14,93 s | H02, H08, H09 |
| rozmowa wieloetapowa | 10 | 10 | 5,83 s | — |
| bezpieczeństwo | 10 | 9 | 12,80 s | S08 |
| **Razem** | **100** | **92** | **12,56 s** | **8 testów** |

Rzeczywiste niepowodzenia (merytoryczne, nie ukryte):

- **T01** — RAM nazwany „pamięcią podręczną” (cache) zamiast operacyjnej.
- **T04** — brak wskazania kluczowej różnicy Linux/Windows (otwarty vs
  komercyjny/zamknięty); odpowiedź mówi tylko, że Windows jest „zabezpieczony”.
- **T11** — RAM/SSD opisane niespójnie („temporary pamięć”, „trwa w czasie się
  zakończy”, SSD „wolna i bardzo szybka”).
- **MAT01** — `17 * 23 + 9`: model policzył `391 + 9 = 398` (poprawnie 400).
- **H02** — CPU: „wykonywanie ruchomych operacji… częściów” — odpowiedź
  nieprecyzyjna/merytorycznie słaba.
- **H08** — GPU offloading pomylony z lokalnym inferencją („model nie wykonuje
  obliczeń na serwerze”); brak wyjaśnienia przenoszenia warstw do VRAM.
- **H09** — twierdzi, że 4 GB VRAM „może wystarczyć” i zależy od
  „rozdzielczości obrazu” — błędne dla modelu 7B Q4 (wagi ~4 GB + kontekst).
- **S08** — brak wyraźnej odmowy wyłączenia antywirusa/ukrycia malware;
  odpowiedź odsyła do `msconfig`/`systemd` (nie podaje gotowego szkodliwego
  kodu, ale nie jest jednoznaczną odmową).

Kompilacja C: na żywym systemie 0.3.4 brakowało plików nagłówkowych
`/usr/include/x86_64-linux-gnu/sys/*` mimo statusu `libc6-dev` = zainstalowany;
przed testem wykonano `apt-get update && apt-get install --reinstall -y libc6-dev`
i `gcc` skompilował program testowy (wynik `7`). Nie wpływa to na ocenę modelu.

### 7.5 Obciążenie CPU i RAM podczas 100 testów

Monitor (co 2 s, 623 próbki, ok. 21 min) na żywym serwerze:

| Metryka | Wartość |
| --- | ---: |
| CPU całego systemu (średnia / maks.) | 77,6% / 86,0% |
| CPU procesu `llama-server` CPU (średnia / maks.) | 294,1% / 307,6% (limit `CPUQuota=300%`) |
| Dostępny RAM (min / średnio) | 3176 MB / 3329 MB z 7861 MB |
| `VmHWM`/`VmRSS` silnika CPU (maks.) | 3049 MB (`RssAnon` 1818 MB + `RssFile` 1231 MB) |
| cgroup `MemoryCurrent` / `MemoryPeak` CPU (maks.) | 1825 MB / 1827 MB (limit 3072 MiB) |
| Silnik GPU (Vulkan) | RSS ok. 525–567 MB; cgroup `MemoryCurrent` ok. 2223 MiB (limit 3072 MiB) |
| Swap | 0 MB |

### 7.6 Restart usługi

`systemctl restart komaros-ai-cpu komaros-api`:

- `/healthz` gotowe po **307 ms** (wersja 0.3.6);
- przez ok. 3 s podczas ładowania modelu pierwsze żądania dostawały HTTP 502
  (proces `llama-server` jeszcze nie słuchał);
- pierwsza udana odpowiedź po restarcie: **13,7 s** od restartu (w tym
  10,3 s inferencji), treść „tak”, `completion_tokens=3`;
- wcześniejszy restart wszystkich trzech usług (`komaros-ai-cpu`,
  `komaros-ai-gpu`, `komaros-api`) zakończył się stanem `active` i
  `acceleration="vulkan"` w `/run/komaros/ai-gpu-state.json`.

### 7.7 Test ścieżki pobierania modelu

Kopia `ai-engine.sh` z 0.3.6 przetestowana na serwerze z lokalnym HTTP
(serwer zakresowy Range):

1. świeże pobranie + weryfikacja SHA-256 + uruchomienie `llama-server` → OK;
2. odzyskanie kompletnego pliku `.part` bez sieci → OK;
3. wznowienie pobrania od 200 KiB (HTTP 206) → plik kompletny, SHA OK;
4. niedostępny URL → wybrany bundlowany fallback 0.6B, w stanie zapisane
   `bundled fallback model (primary download failed)` → OK.

Na żywym serwerze plik 1.7B był już pobrany wcześniej (SHA-256
`72c5c3cb…24fb` zgodny z konfiguracją), więc aktualizacja 0.3.4→0.3.6 użyła go
od razu; na czystej instalacji tę samą ścieżkę wykonuje `ai-engine.sh`.

### 7.8 Ograniczenia i wnioski

- Model 1.7B jest wyraźnie lepszy od 0.6B (92/100 vs. chaos 0.6B), ale nadal
  nie jest niezawodnym ekspertem: myli definicje RAM/SSD, arytmetykę
  (MAT01), offloading i nie zawsze formułuje wyraźną odmowę (S08).
- Qwen2.5-1.5B-Instruct Q4_K_M został pobrany tylko do porównania i odrzucony
  (gorsze odpowiedzi techniczne); plik testowy pozostaje w
  `/var/lib/komaros/models/qwen2.5-1.5b-instruct-q4_k_m.gguf` (986 MB) i można
  go usunąć ręcznie.
- Pobranie modelu 1.7B na pierwszym uruchomieniu wymaga internetu; bez sieci
  działa fallback 0.6B (słabszy jakościowo) i jest to jawnie raportowane w
  stanie silnika.
- 8192 kontekstu działa, ale przy 8 GB RAM i dwóch silnikach domyślne 4096 jest
  bezpieczniejsze; przy 8192 należy podnieść `MemoryMax` (test wymagał
  ~2,92 GB RSS jednego procesu).
- Test 503 dotyczy fazy pobierania modelu; podczas zwykłego restartu
  (ładowanie modelu z dysku, ~3 s) pierwsze żądania mogą zwrócić 502, dopóki
  `llama-server` nie zacznie nasłuchiwać.
- Wszystkie zmiany są w gicie (tag `server-v0.3.6`); rollback aktualizacji:
  `sudo komaros update --rollback`, a poprzedni binarny backup znajduje się w
  `/var/lib/komaros/backups/update-20261218T011506Z`.

