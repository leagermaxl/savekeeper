# SPEC-08: LLM-классификатор

| Поле | Значение |
|---|---|
| ID | SPEC-08 |
| Статус | in-progress |
| Фаза | P2 |
| Крейт(ы) | `sk-llm` |
| Зависит от | SPEC-01, SPEC-02, SPEC-07 |
| Используется в | SPEC-09, SPEC-11 |
| Последнее изменение | 2026-12-29 (§4.8: согласие в командной строке, задача T-08-18); 2026-12-29 (§4.8: согласие действует только для режима из настроек, T-11-16); 2026-12-29 (§4.8: согласие сбрасывает и смена режима — T-11-09); 2026-12-25 (T-08-17: `is_local` у Ollama — только loopback, §4.2.1; детали `probe_server`, `preview_items`, `example_items`, `first_items`, `api_key_state` — §4.2.1, §4.8, §4.10, §4.12); 2026-12-25 (§1: оговорка о начале файлов по уточнённому P2 SPEC-00; §4.1, §4.8, §4.10: `probe_server`, `endpoint_is_local`, `api_key_state`, `example_items`, `sk_engine::preview_items`; новая T-08-17 — SPEC-11 §4.16); 2026-12-25 (T-08-16: `ClassifyRunner::with_preview`, `reason` в `llm.privacy_blocked` — код `PrivacyViolation::code()` — §4.8, §4.12); 2026-12-25 (§4.8: подтверждение через `CloudConfirmation`, `peek_count`, сброс согласия; §6.2; новая T-08-16; §9: пункт о подтверждении закрыт); 2026-10-31 (T-08-15: исключения правила токена в `final_check` для UWP/SID в `path` и `ext_histogram[].ext` — §4.8); 2026-10-19 (T-08-14: формат кейса eval §6.3; NFR-08-02 — accuracy по `acceptable`, порог для `qwen3.5:9b`; задача T-08-15 — ложные срабатывания `final_check` на UWP/SID); 2026-10-19 (T-08-13: формат `recommended.yaml`, `llm_health`/`LlmHealth` — §4.11; API fallback без `think` — §4.2.1); 2026-10-19 (§4.2.1: `"think": false` и fallback без него; §4.11: `qwen3.5:9b`, `qwen3.5:4b`; §6.3: происхождение eval-набора); 2026-10-18 (T-08-12: встраивание в engine — SPEC-01 §4.4; подтверждение облака без hook → `llm.cloud_declined`, §9); 2026-10-18 (T-08-11: детали content peek и скраба — §4.9; `final_check` — повторное раскодирование до 4 раундов и исключение JSON-экранирований из пути в сыром представлении, §4.8); 2026-10-18 (T-08-10: детали `ClassifyRunner` — отбор, ретраи, health, issues, `with_env` — §4.12); 2026-10-18 (T-08-09: детали `SecretStore`, `FallbackStore` — §4.10); 2026-10-18 (T-08-08: `LlmError::{MaxTokens, Refusal}`, `Classifier::usage`, `UsageStats`/`ModelPricing`/`CostEstimate` — §4.1; детали Anthropic — §4.2.3; NFR-08-03: $0.05 → $0.40, исправлена арифметика); 2026-10-18 (T-08-07: детали OpenAI-compat — fallback, health, `is_local` по loopback, внешний URL через секцию `local` — §4.2.2, §4.4); 2026-10-18 (T-08-06: детали Ollama, health без модели, авто-детект — §4.2.1; общий маппинг HTTP-ошибок — §4.12; прокси для loopback — §5); 2026-10-18 (T-08-05: `peek_digest`, формат `result`, условия компакции, TTL и API кэша — §4.7); 2026-10-18 (T-08-04: формат усечения дат, `null` опускаются, лимит 4 000 на `summary` и порядок отбрасывания — §4.3, §5; правила `final_check` и API приватности — §4.1, §4.8); 2026-10-18 (T-08-03: порог `min_confidence_to_apply` — аргумент `apply_classification`, §4.1); 2026-10-18 (T-08-01: поля `HealthReport` в §4.1 — FR-08-08; статус in-progress); 2026-10-02 (промпт: `sample_names` — пути файлов и папок, SPEC-03 §4.4; 2026-10-01: `LlmConfig` — в `sk-core::config`; `MockClassifier` в `sk-llm` под feature `mock`) |

## 1. Цель

Классифицировать папки, которые не распознали правила и эвристики (`Category::Unknown`
+ `FolderSummary` из SPEC-07). Модель определяет, что это за приложение, какая это категория
данных, насколько данные важны и почему, и предлагает `include`/`exclude`. LLM является
надстройкой (принцип P4): без неё программа полностью работает. Приватность обязательна (P2):
наружу уходят только обезличенные метаданные, облако выключено по умолчанию. Начало текстовых
файлов уходит, только если пользователь это включил и подтвердил (§4.9).

## 2. Область

### 2.1 Входит
- Трейт `Classifier` и три провайдера: Ollama, OpenAI-совместимый (llama.cpp server, LM Studio, vLLM), Anthropic.
- Системный промпт, JSON-схема ответа, версионирование промпта.
- Батчинг, лимиты, таймауты, ретраи, параллелизм, отмена.
- Кэш результатов (JSONL).
- Приватность: redact, превью отправляемого, `allow_content_peek`.
- Хранение API-ключа.
- Health-check и авто-детект локальных провайдеров, рекомендуемые модели.
- Валидация и нормализация ответа.
- Eval-набор и метрика качества.

### 2.2 Не входит
- Вычисление `FolderSummary` (SPEC-03) и отбор кандидатов (SPEC-07).
- Итоговый score (SPEC-09). LLM даёт только `importance` и `confidence` как вход.
- Агентный режим и эмбеддинги (см. §9, backlog SPEC-00 §9).
- Загрузка и запуск локальных моделей самой программой (пользователь ставит Ollama/LM Studio сам, UI даёт инструкцию).

## 3. Требования

### 3.1 Функциональные
- **FR-08-01** — `llm.mode = off | local | cloud` (SPEC-01 §4.8.2), по умолчанию `off`. В режиме `off` крейт не делает ни одного сетевого запроса.
- **FR-08-02** — На вход подаются только `FolderSummary` после `sk-core::privacy::redact` (SPEC-02 §4.2). Абсолютные пути, имя пользователя и имя машины не отправляются никогда.
- **FR-08-03** — Ответ — строго JSON по схеме §4.5. Невалидный ответ → ретрай (1 раз) → иначе элемент остаётся `Unknown` с issue.
- **FR-08-04** — Кэш: повторная классификация неизменившейся сводки той же моделью и версией промпта не делает запроса.
- **FR-08-05** — Перед первым облачным запросом за скан UI показывает превью отправляемых данных (§4.8) и требует подтверждения. Галочка «больше не спрашивать» хранится в конфиге.
- **FR-08-06** — `max_items_per_scan` (по умолчанию 300) ограничивает число элементов на скан. Приоритет отбора: больший `total_bytes × recency`, но не более 50 ГБ на элемент (огромное почти всегда кэш или игры).
- **FR-08-07** — Результат превращается в `Evidence { source: Llm { provider, model }, message_key: "evidence.llm", message_args: { reason, app_guess } , confidence }` и обновляет `category`, `app`, `include`/`exclude` находки.
- **FR-08-08** — Health-check провайдера доступен из UI («Проверить подключение»): доступность, наличие модели, время ответа.
- **FR-08-09** — Авто-детект: при `mode = local` без настроек проверяются `http://127.0.0.1:11434` (Ollama) и `http://127.0.0.1:1234` (LM Studio), `http://127.0.0.1:8080` (llama.cpp server).
- **FR-08-10** — Отмена прерывает текущие HTTP-запросы (drop future) за ≤ 1 с. Уже полученные результаты сохраняются в кэш.

### 3.2 Нефункциональные
- **NFR-08-01** — Local (7–8B, GPU): ≤ 3 с на батч из 8 элементов. Cloud (Haiku 4.5): ≤ 5 с на батч из 20.
- **NFR-08-02** — Accuracy по категории с учётом `acceptable_categories` на eval-наборе (§6.3): ≥ 0.80 для `claude-haiku-4-5`, ≥ 0.70 для локальной модели по умолчанию (`qwen2.5:7b-instruct`) и для `qwen3.5:9b`.
- **NFR-08-03** — Стоимость облачного скана из 300 элементов на Haiku 4.5 ≤ $0.40 (≈ 300 × 600 входных токенов × $1/MTok + 300 × 120 выходных × $5/MTok ≈ $0.36; оценка и фактическое значение показываются в UI).
- **NFR-08-04** — API-ключ не попадает в логи, отчёты, `scans/*.json` и сообщения об ошибках.

## 4. Дизайн

### 4.1 Публичный API

```rust
// sk-llm
pub struct ClassifyItem {
    pub id: String,                     // FindingId (SPEC-02 §2.7), связывает ответ с находкой
    pub summary: FolderSummary,         // уже после redact
    pub peek: Vec<ContentPeek>,         // пусто, если allow_content_peek = false (§4.9)
    pub hint: Option<String>,           // подсказка эвристики: "unity-like", "electron" ...
}

pub struct Classification {
    pub id: String,
    pub category: Category,             // SPEC-02 §2.3; после валидации
    pub app_guess: Option<String>,      // "OBS Studio"
    pub importance: f32,                // 0..=1, clamp
    pub confidence: f32,                // 0..=1, clamp
    pub reason: String,                 // ≤ 200 символов, обрезается
    pub suggested_include: Vec<String>, // глобы относительно корня, валидированные
    pub suggested_exclude: Vec<String>,
    pub from_cache: bool,
}

pub struct ClassifierInfo {
    pub provider: &'static str,         // "ollama" | "openai_compat" | "anthropic" | "mock"
    pub model: String,
    pub is_local: bool,
    pub max_batch: usize,
    pub max_concurrency: usize,
}

/// FR-08-08. Недоступный провайдер — `Err(LlmError::Unreachable)`, не поле отчёта.
pub struct HealthReport {
    pub model_available: bool,
    pub latency_ms: u64,
    pub server_version: Option<String>, // например Ollama `/api/version`
}

#[async_trait]
pub trait Classifier: Send + Sync {
    fn info(&self) -> ClassifierInfo;
    async fn health(&self) -> Result<HealthReport, LlmError>;
    /// Классифицирует ОДИН батч (≤ info().max_batch). Порядок ответа не гарантирован — сопоставление по id.
    async fn classify(&self, items: &[ClassifyItem], cancel: &CancellationToken)
        -> Result<Vec<Classification>, LlmError>;
    /// Накопленный usage с создания (общий с клонами). Учитывается каждый 2xx-ответ, включая
    /// обрезанные и отказы (они оплачены). Runner берёт разницу до/после для `RunOutput.usage`.
    fn usage(&self) -> UsageStats { UsageStats::default() }
}

pub struct UsageStats { pub requests: u64, pub input_tokens: u64, pub output_tokens: u64,
    pub cache_creation_input_tokens: u64, pub cache_read_input_tokens: u64, pub cost_usd: f64 } // + add(&mut self, &UsageStats)
/// Цены за 1 млн токенов. for_model: только provider "anthropic", точный id без учёта регистра,
/// иначе None (стоимость 0). cache write = 1.25 × input, cache read = 0.1 × input.
pub struct ModelPricing { pub input_per_mtok: f64, pub output_per_mtok: f64, pub cache_write_per_mtok: f64, pub cache_read_per_mtok: f64 }
// ModelPricing::for_model(provider, model) -> Option<Self>; cost_usd(&UsageStats) -> f64
/// Оценка: n × EST_INPUT_TOKENS_PER_ITEM (600) входа + n × EST_OUTPUT_TOKENS_PER_ITEM (120) выхода, без скидки кэша.
pub struct CostEstimate { pub items: usize, pub input_tokens: u64, pub output_tokens: u64, pub usd: f64 } // CostEstimate::new(&ModelPricing, n)

/// Оркестратор фазы Classify: кэш, отбор, батчинг, параллелизм, ретраи, прогресс.
pub struct ClassifyRunner { classifier: Arc<dyn Classifier>, cache: LlmCache, cfg: LlmConfig }

impl ClassifyRunner {
    pub fn from_config(cfg: &LlmConfig, data_dir: &Path, secrets: &dyn SecretStore) -> Result<Option<Self>, LlmError>; // None при mode=off
    pub fn preview(&self, items: &[ClassifyItem]) -> RequestPreview;             // §4.8
    pub async fn run(&self, items: Vec<ClassifyItem>, events: &EventSink, cancel: &CancellationToken)
        -> RunOutput;                                                            // never Err: ошибки → issues
    pub fn estimate_cost(&self, n_items: usize) -> Option<CostEstimate>;         // только cloud: ModelPricing::for_model(info.provider, &info.model).map(|p| CostEstimate::new(&p, n))
}

pub struct RunOutput { pub results: Vec<Classification>, pub issues: Vec<ScanIssue>, pub usage: UsageStats }

#[derive(thiserror::Error, Debug)]
pub enum LlmError {
    #[error("provider unreachable: {0}")] Unreachable(String),
    #[error("model not found: {0}")] ModelNotFound(String),
    #[error("auth failed")] Auth,
    #[error("rate limited, retry after {0:?}")] RateLimited(Option<Duration>),
    #[error("overloaded")] Overloaded,
    #[error("bad response: {0}")] BadResponse(String),
    #[error("timeout")] Timeout,
    #[error("cancelled")] Cancelled,
    /// stop_reason max_tokens / model_context_window_exceeded: runner делит батч пополам (§5).
    #[error("response truncated at max_tokens")] MaxTokens,
    /// stop_reason refusal: элементы остаются Unknown, issue llm.refusal, без ретраев.
    #[error("model refused to answer")] Refusal,
}

// Для экрана «Настройки» (T-08-17)
pub async fn probe_server(endpoint: &str) -> Result<Option<DetectedProvider>, LlmError>; // Ollama, затем openai_compat
pub fn endpoint_is_local(endpoint: &str) -> Result<bool, LlmError>;                       // то же правило, что is_local, §4.2.2
pub enum ApiKeyState { None, Stored, EnvVar { name: String } }
pub fn api_key_state(cfg: &CloudLlmConfig) -> ApiKeyState;                                // порядок FallbackStore
pub fn example_items() -> Vec<ClassifyItem>;                                              // встроенный образец
```

Интеграция в `sk-engine` (SPEC-01 §4.4, фаза `Classify`): engine собирает `ClassifyItem` из
находок `Unknown` + `ScanReport::unknown_summaries`, вызывает `ClassifyRunner::run` и применяет
результаты через `apply_classification(&mut Finding, &Classification, &ClassifierInfo, min_confidence_to_apply: f32)` (порог — `LlmConfig::min_confidence_to_apply`, §4.6 п. 8).

### 4.2 Провайдеры

Rust не имеет официального Anthropic SDK, поэтому все провайдеры реализованы на `reqwest`
(rustls, без native-tls) поверх raw HTTP.

#### 4.2.1 Ollama
- `POST {endpoint}/api/chat`:
  ```json
  { "model": "qwen2.5:7b-instruct", "stream": false, "think": false,
    "messages": [{"role":"system","content":"<SYSTEM_PROMPT>"},{"role":"user","content":"<ITEMS_JSON>"}],
    "format": { /* JSON Schema §4.5 */ },
    "options": { "temperature": 0, "num_ctx": 8192, "seed": 42 },
    "keep_alive": "10m" }
  ```
- Ответ: `message.content` — строка JSON.
- `"think": false` выключает режим рассуждения у моделей, где он включён по умолчанию (Qwen3.5 и др.): классификации он не нужен, а замедляет ответ в разы. Если сервер отвечает 400 с упоминанием `think` (модель без режима рассуждения или старая версия Ollama), запрос повторяется без поля сразу в том же вызове `classify` (не считается ретраем); флаг «без `think`» кэшируется на экземпляр и его клоны, как fallback OpenAI-compat (§4.2.2). Поле `thinking` в ответе игнорируется. API: `OllamaClassifier::uses_no_think_fallback()`; fallback срабатывает на HTTP 400, тело которого (без учёта регистра) содержит `think`.
- Health: `GET /api/version` (доступность) + `GET /api/tags` (список моделей → есть ли настроенная). `/api/version` не 200 → `Unreachable` (по адресу не Ollama); ошибка `/api/tags` маппится как HTTP-ошибка классификации (§4.12). `latency_ms` — обе проверки вместе, таймаут каждого запроса health — `min(timeout_s, 10 с)`. Модель не установлена → `Ok` с `model_available = false`; `classify` в этом случае даёт `ModelNotFound` (404 с упоминанием model в `error`). Имя модели без тега = `:latest`, сравнение без учёта регистра.
- `max_batch = 8`, `max_concurrency = 1` (локальная GPU, параллельность только мешает); значения из конфига, минимум 1. `is_local = true` только для loopback-endpoint, правило §4.2.2: к Ollama на другом компьютере применяются все правила облака (T-08-17). Неверный URL endpoint → `Unreachable("invalid endpoint URL …")`.
- API: `OllamaClassifier::new(&LocalLlmConfig) -> Result<Self, LlmError>`, `OLLAMA_PROVIDER = "ollama"`, `HEALTH_TIMEOUT = 10 с`.
- Авто-детект (FR-08-09): `detect_local_providers() -> Vec<DetectedProvider { kind, endpoint, models, server_version }>` по `LOCAL_CANDIDATES`, кандидаты по очереди, таймаут `DETECT_TIMEOUT = 2 с` на запрос. Проба Ollama — `GET /api/version` (200 + строка `version`), модели из `/api/tags`; OpenAI-compat — `GET /v1/models` (200 + массив `data`), модели — `data[].id`. Кто вызывает детект (`from_config` при `mode = local` или UI) — T-08-10/T-08-13.
- `probe_server(endpoint)` (T-08-17): те же пробы по одному адресу, сначала Ollama, `DETECT_TIMEOUT` на запрос, пробелы вокруг адреса отбрасываются. `Err(Unreachable)` — только для неверного URL, запрос тогда не делается. Сервер не ответил, требует ключ или это не Ollama и не OpenAI-compat → `Ok(None)`.

#### 4.2.2 OpenAI-совместимый (llama.cpp `llama-server`, LM Studio, vLLM)
- `POST {endpoint}/v1/chat/completions`:
  ```json
  { "model": "<model>", "temperature": 0,
    "messages": [...],
    "response_format": { "type": "json_schema",
                         "json_schema": { "name": "classifications", "strict": true, "schema": { /* §4.5 */ } } } }
  ```
- Ответ: `choices[0].message.content`.
- Health: `GET /v1/models` (таймаут `min(timeout_s, HEALTH_TIMEOUT)`): 401/403 → `Auth`; иной не-2xx или тело без массива `data` → `Unreachable`; `model_available` — есть `data[].id`, равный модели без учёта регистра, либо последний сегмент пути id без `.gguf` (llama.cpp); `server_version = None`.
- Если сервер не поддерживает `json_schema` (HTTP 400 с упоминанием `response_format`), происходит fallback на `{"type":"json_object"}` + схема в промпте. Флаг кэшируется на сессию. Детали: fallback срабатывает при HTTP 400, если в теле ответа (без учёта регистра) есть `response_format`; повторный запрос с `json_object` делается сразу в том же вызове `classify` и не считается ретраем; если он тоже неуспешен, ошибка маппится по §4.12, второго fallback нет. Флаг живёт в экземпляре и его клонах (`Arc<AtomicBool>`). В режиме `json_object` к системному промпту дописывается `FALLBACK_SCHEMA_INTRO` и компактная схема §4.5; кэш-ключ от режима не зависит.
- Ошибки: 404 с упоминанием model → `ModelNotFound`, как у Ollama; пустой или `null` `choices[0].message.content` → `BadResponse`; `finish_reason = length` отдельно не обрабатывается (обрезанный JSON → `BadResponse`).
- `max_batch = 8`, `max_concurrency = 1` (настраивается).
- API-ключ опционален (`Authorization: Bearer`, заголовок помечен sensitive, `Debug` не показывает ключ; пустой ключ — без заголовка).
- `is_local = true` только для loopback-endpoint (127.0.0.0/8, `::1`, `localhost`). Облачный `openai_compat` с внешним URL (§4.4) задаётся секцией `local` с `kind = openai_compat` и внешним `endpoint`: такой классификатор имеет `is_local = false`, и к нему применяются все правила облака (подтверждение превью, `allow_content_peek_cloud`, предупреждение о приватности) — решение принимается по `info().is_local`, а не по секции конфига (T-08-10). Отдельного `endpoint` в `CloudLlmConfig` нет.
- API: `OpenAiCompatClassifier::new(&LocalLlmConfig) -> Result<Self, LlmError>`, `with_api_key(self, impl Into<String>)`, `uses_json_object_fallback()`; константы `OPENAI_COMPAT_PROVIDER = "openai_compat"`, `JSON_SCHEMA_NAME = "classifications"`, `FALLBACK_SCHEMA_INTRO`.

#### 4.2.3 Anthropic (Messages API)
- `POST https://api.anthropic.com/v1/messages`, заголовки: `x-api-key`, `anthropic-version: 2023-06-01`, `content-type: application/json`.
- Тело:
  ```json
  { "model": "claude-haiku-4-5",
    "max_tokens": 4096,
    "system": [{ "type": "text", "text": "<SYSTEM_PROMPT>", "cache_control": { "type": "ephemeral" } }],
    "messages": [{ "role": "user", "content": "<ITEMS_JSON>" }],
    "output_config": { "format": { "type": "json_schema", "schema": { /* §4.5 */ } } } }
  ```
- Модели: по умолчанию `claude-haiku-4-5` (дёшево, поддерживает structured outputs). Опция качества — `claude-sonnet-5`. Для Sonnet 5 дополнительно передаётся `"output_config": { "effort": "low", "format": … }`: классификация не требует глубокого рассуждения. Для Haiku 4.5 параметр `effort` **не передаётся** (ошибка API). Model id — только точные строки без суффиксов дат.
- Structured outputs (`output_config.format`) гарантируют валидный JSON по схеме. Числовые и строковые ограничения (`minimum`, `maximum`, `maxLength`) схемой API **не поддерживаются**, поэтому в отправляемой схеме их нет, а проверка идёт на клиенте (§4.6). Каждый объект схемы должен иметь `additionalProperties: false`.
- Ответ: `content[]` → первый блок `type = "text"` → JSON (блоки thinking пропускаются; нет text-блока → `BadResponse`). Обязательно проверяется `stop_reason`: `end_turn` — ок; `max_tokens` (и `model_context_window_exceeded`) → `LlmError::MaxTokens` — батч делится пополам и повторяется; `refusal` → `LlmError::Refusal` — элементы батча остаются `Unknown` с issue `llm.refusal`; иной или отсутствующий `stop_reason` → `BadResponse`. HTTP 404 с упоминанием модели → `ModelNotFound`, как у других провайдеров.
- Prompt caching: `cache_control` на системном промпте. Минимальный кэшируемый префикс зависит от модели: для Haiku 4.5 — 4096 токенов, для Sonnet 5 — 1024. Системный промпт (~1500 токенов) на Haiku кэшироваться не будет, и это допустимо. Проверяется по `usage.cache_read_input_tokens`, значение пишется в `UsageStats`.
- Ошибки: `429 rate_limit_error` → ждать `retry-after` (секунды), иначе backoff. `529 overloaded_error` и `5xx` → backoff. `401/403` → `LlmError::Auth` без ретраев. `400` → `BadResponse` без ретраев.
- Health: минимальный запрос `max_tokens: 1` с текстом `"ping"` (стоит доли цента) **или** `GET /v1/models/{model}` (бесплатно, предпочтительно). Реализован `GET /v1/models/{model}`, таймаут `min(timeout_s, HEALTH_TIMEOUT)`: 2xx → `model_available = true`; 404 → `Ok` с `model_available = false`; прочие статусы — по §4.12; нет соединения → `Unreachable`; `server_version = None`.
- `max_batch = 20`, `max_concurrency = 4`. `is_local = false`. `effort: "low"` передаётся для `claude-sonnet-5` и `claude-sonnet-5-*`, для прочих моделей — никогда.
- API: `AnthropicClassifier::new(&CloudLlmConfig, api_key: impl Into<String>) -> Result<Self, LlmError>` (пустой ключ или недопустимый в заголовке → `Auth`; ключ — redacted `Debug`, заголовок sensitive), `with_endpoint(self, &str)` (тесты, шлюзы); константы `ANTHROPIC_PROVIDER`, `ANTHROPIC_ENDPOINT`, `ANTHROPIC_VERSION = "2023-06-01"`, `ANTHROPIC_MAX_TOKENS = 4096`. Цены `ModelPricing::for_model`: `claude-haiku-4-5` $1/$5, `claude-sonnet-5` $2/$10 за 1 млн входных/выходных токенов.

#### 4.2.4 Mock
`MockClassifier` для тестов: возвращает ответы из таблицы (`HashMap<PathTemplate, Classification>`)
и умеет симулировать задержку, ошибки 429/529, невалидный JSON и отмену.

Живёт в `sk-llm` (модуль `mock`): публичен под feature `mock`, в тестах самого крейта доступен через `cfg(test)`.
Другие крейты (`sk-engine`) подключают его как `sk-llm = { features = ["mock"] }` в `[dev-dependencies]`.
В `sk-testkit` его нет: зависимость `sk-testkit → sk-llm` вместе с dev-зависимостью `sk-llm → sk-testkit`
дала бы в unit-тестах `sk-llm` две копии крейта, и мок реализовывал бы «чужой» трейт `Classifier`.

### 4.3 Системный промпт (prompt_version = "v1")

Хранится в `crates/sk-llm/prompts/classify_v1.txt` (include_str!). Изменение текста требует
увеличить `PROMPT_VERSION`, что инвалидирует кэш.

```text
You are a file-system analyst helping a Windows user decide what to back up before reinstalling Windows.
Everything that can be re-downloaded or reinstalled should NOT be backed up; everything the user created
or configured and cannot easily recreate SHOULD be backed up.

You receive a JSON array of folder summaries. Each item has an "id" and a "summary" with:
- path: an anonymized path template. Tokens: {HOME} user profile, {APPDATA} Roaming, {LOCALAPPDATA} Local,
  {LOCALLOW} LocalLow, {DOCUMENTS}, {SAVED_GAMES}, {PROGRAMDATA}, {DRIVE:X} other drives.
- total_bytes, file_count, dir_count, max_depth
- newest_mtime / oldest_mtime (RFC 3339)
- ext_histogram: most common extensions with counts and bytes
- sample_names: up to 20 relative paths of files and folders (some parts may be "<redacted>")
- top_children: largest subfolders
- markers: precomputed hints (HasExecutables, CacheLike, ConfigLike, SqliteFiles, ElectronApp, UnityGame, ...)
- optional "peek": the first bytes of a few small text config files (secrets removed)
- optional "hint": a guess from local heuristics; it may be wrong

For EACH item return one object with:
- id: copy the input id exactly
- category: one of
  game_save      - saved games / progress
  game_config    - game settings, keybindings, mods configuration
  app_config     - small application settings/preferences
  app_data       - application data the user would miss (databases, profiles, libraries, local projects)
  user_files     - documents, media or projects created by the user
  dev_environment- developer tools configuration, SDK settings, keys used for development
  credentials    - password databases, private keys, certificates, tokens
  system_settings- operating system level settings
  reinstallable  - program binaries, downloaded content, anything restored by reinstalling or re-downloading
  cache          - caches, temporary files, logs, crash dumps, update leftovers
  unknown        - you cannot tell with reasonable confidence
- app_guess: the most likely application or game name, or null
- importance: 0.0-1.0, how painful it would be to lose this folder (1.0 = irreplaceable user work)
- confidence: 0.0-1.0, how sure you are about the category
- reason: one short sentence (max 200 characters) explaining the decision in plain English
- suggested_include: glob patterns relative to the folder to back up (empty = everything)
- suggested_exclude: glob patterns relative to the folder to skip (caches, logs, binaries inside it)

Rules:
- Judge by structure and names only. Never invent facts; if unsure use "unknown" with low confidence.
- Large folders dominated by .exe/.dll/.pak/.bundle files are usually "reinstallable".
- Folders named like caches or full of .tmp/.log/.dmp are "cache" even if large.
- Small JSON/INI/XML/CFG-dominated folders with recent changes are usually "app_config".
- SQLite databases or Electron "IndexedDB"/"Local Storage" with recent changes are usually "app_data".
- Prefer suggesting excludes for cache-like subfolders instead of rejecting the whole folder.
- Return exactly one result per input id, in any order. Output JSON only.
```

Сообщение `user` — компактный JSON `{"items":[{id, summary, peek?, hint?}, …]}` (serde, без
форматирования, поля с пустыми массивами и `null` опускаются). Метки времени усекаются до дня, чтобы
кэш-ключ не менялся из-за секунд (§4.7): перевод в UTC, затем полночь UTC в RFC 3339
(`2026-10-18T00:00:00Z`); дата с годом вне 0..=9999 опускается. Имена в `sample_names` и
`top_children[].name` обрезаются до 120 символов. Строит JSON `sk_llm::summary_for_prompt`
(вход уже обезличен, повторной обезлички нет; страховка — `final_check`, §4.8).

### 4.4 Конфигурация

Секция `llm` (SPEC-01 §4.8.2), расширенная. Тип `LlmConfig` (и `LlmMode`, SPEC-02 §6) определён в `sk-core::config` и реэкспортируется из `sk-llm`; поля и дефолты ниже нормативны:
```jsonc
"llm": {
  "mode": "off",
  "local":  { "kind": "ollama", "endpoint": "http://127.0.0.1:11434", "model": "qwen2.5:7b-instruct",
              "timeout_s": 120, "max_batch": 8, "max_concurrency": 1 },
  "cloud":  { "kind": "anthropic", "model": "claude-haiku-4-5", "api_key_source": "credential_manager", // | "env"
              "api_key_env": "ANTHROPIC_API_KEY", "timeout_s": 60, "max_batch": 20, "max_concurrency": 4 },
  "max_items_per_scan": 300,
  "allow_content_peek": false,          // для local; для cloud требуется отдельно:
  "allow_content_peek_cloud": false,
  "confirm_cloud_each_scan": true,
  "min_confidence_to_apply": 0.5
}
```
`kind` для local: `ollama | openai_compat`. Для cloud в v1 поддерживается только `anthropic`
(а также `openai_compat` с внешним URL — только с явным предупреждением о приватности; задаётся секцией `local`, см. §4.2.2).

### 4.5 JSON-схема ответа

```json
{
  "type": "object",
  "additionalProperties": false,
  "required": ["results"],
  "properties": {
    "results": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "category", "app_guess", "importance", "confidence", "reason",
                     "suggested_include", "suggested_exclude"],
        "properties": {
          "id":         { "type": "string" },
          "category":   { "type": "string", "enum": ["game_save","game_config","app_config","app_data","user_files",
                                                     "dev_environment","credentials","system_settings",
                                                     "reinstallable","cache","unknown"] },
          "app_guess":  { "anyOf": [{ "type": "string" }, { "type": "null" }] },
          "importance": { "type": "number" },
          "confidence": { "type": "number" },
          "reason":     { "type": "string" },
          "suggested_include": { "type": "array", "items": { "type": "string" } },
          "suggested_exclude": { "type": "array", "items": { "type": "string" } }
        }
      }
    }
  }
}
```
Значения `enum` совпадают с `serde(rename_all = "snake_case")` для `Category` (SPEC-02 §2.3).
Тест проверяет это автоматически.

### 4.6 Валидация и нормализация ответа

1. Парсинг JSON. При ошибке — один ретрай с тем же батчем, затем issue `llm.bad_json`.
2. Сопоставление по `id`. Лишние id игнорируются, отсутствующие → повтор для них одним мини-батчем, затем `Unknown`.
3. `category`: неизвестное значение → `Unknown`.
4. `importance`, `confidence`: NaN → 0, clamp к `[0, 1]`.
5. `reason`: trim, удаление управляющих символов, обрезка до 200 символов по границе char, не пустой (иначе `"—"`).
6. `app_guess`: trim, ≤ 80 символов, пустая строка → None.
7. Глобы: парсятся `globset`. Невалидные, абсолютные, содержащие `..` или начинающиеся с диска отбрасываются. Не более 20 шт. каждого вида.
8. Применение: если `confidence < min_confidence_to_apply`, категория остаётся `Unknown`, но `Evidence` добавляется (reason видна пользователю). LLM **не может** переопределить находки из правил и Ludusavi. Engine передаёт в LLM только `Unknown`, а SPEC-09 разрешает конфликты по приоритету источников.

### 4.7 Кэш

- Файл: `savekeeper-data/cache/llm-cache.jsonl`. Решение по вопросу SPEC-01 §9: **JSONL** (без C-зависимостей, достаточно для ≤ 10⁴ записей).
- Ключ: `blake3( canonical_json(summary_for_prompt) + "\n" + peek_digest + "\n" + provider + ":" + model + "\n" + PROMPT_VERSION )`, hex.
  `summary_for_prompt` — ровно то, что отправляется (после redact, с датами, усечёнными до дня).
  `peek_digest` — blake3 hex от `canonical_json` массива `peek` в отправляемом виде (`[{file, head}]`), пустая строка без peek. `canonical_json` — как в SPEC-02 §2.7 (компактно, ключи объектов отсортированы рекурсивно). `id` и `hint` в ключ не входят (другой `hint` даёт попадание в кэш — учесть в A/B по `hint`, §9). API: `sk_llm::cache_key(&ClassifyItem, provider: &str, model: &str) -> String` (64 символа hex).
- Строка: `{"key": "...", "created_at": "...", "provider": "...", "model": "...", "prompt_version": "v1", "result": { /* Classification без id и from_cache */ }}`. `get` подставляет запрошенный id и `from_cache = true`.
- Загрузка при старте в `HashMap` (последняя запись по ключу побеждает). Дозапись append-only с `flush` после каждого батча; при ошибке `flush` строки остаются в буфере и пишутся следующим `flush` (дубли безвредны). Устаревшие строки: перекрытые более поздней строкой с тем же ключом, другой `prompt_version`, старше TTL, битые. Компакция проверяется при `open` и после каждого `flush` и выполняется, только если есть хотя бы одна устаревшая строка и строк > 20 000 или устаревших > 30%: запись в `llm-cache.jsonl.tmp` рядом (оставшийся после сбоя перезаписывается), `sync_all`, атомарный `rename`; при ошибке компакции старый файл не меняется; ошибка автоматической компакции в `open`/`flush` — только warn в лог, загруженный кэш остаётся рабочим (явный `compact()` возвращает ошибку). Вытеснение живых записей сверх 20 000 не делается.
- API: `LlmCache::{file_path(data_dir), open(path), get(&self, key, id) -> Option<Classification>, insert(&mut self, key, &ClassifierInfo, &Classification), flush, compact, clear, len, is_empty}`, ошибки — `std::io::Error` (перевод в issue — `ClassifyRunner`, T-08-10). Отсутствующий файл — пустой кэш. Константы `CACHE_FILE`, `CACHE_TTL_DAYS = 180`, `COMPACT_MAX_LINES = 20_000`, `COMPACT_STALE_RATIO = 0.30`.
- TTL: 180 дней, проверяется при загрузке (просроченные строки — устаревшие) и в `get`.
- Битые строки пропускаются с warn в лог.
- Кнопка «Очистить кэш LLM» в UI удаляет файл.

### 4.8 Приватность и превью

- `RequestPreview { provider, model, is_local, item_count, peek_count /* элементы, с которыми уйдёт начало содержимого файлов (§4.9); считаются все, а не только sample */, sample: Vec<serde_json::Value> /* первые 3 элемента, ровно как уйдут */, total_bytes_to_send, est_cost_usd }`.
- Вопрос задаётся, когда данные уходят с компьютера (`!is_local`): для `cloud` и для `local` с внешним адресом. UI показывает превью в модальном окне (SPEC-11 §4.12) через `CloudConfirmation` (SPEC-01 §4.4), если `confirm_cloud_each_scan = true`. Отказ → фаза `Classify` пропускается с issue `llm.cloud_declined`. После согласия отправляются только элементы, учтённые в превью (`with_preview`, §4.12).
- `item_count` и `total_bytes_to_send` — верхняя граница: `final_check` выполняется позже и может исключить элементы. UI пишет «до N».
- «Больше не спрашивать» записывает `confirm_cloud_each_scan = false`. Приложение возвращает `true`, если пользователь меняет `cloud.kind`, `local.kind` или `local.endpoint` либо включает `allow_content_peek_cloud`: прежнее согласие относилось к другому получателю или к другим данным. Смена модели согласие не сбрасывает. Уточнение (T-11-09): то же делает смена `llm.mode` на другое значение, если новый получатель вне этого компьютера (`cloud` или `local` с чужим адресом): согласие на облако не распространяется на чужой «локальный» сервер, и наоборот. Повторный выбор того же режима, `off` и сервер этого компьютера галочку не меняют. Согласие действует только для режима из настроек (T-11-16): если режим скана отличается от `llm.mode`, а получатель вне этого компьютера, приложение спрашивает всегда и «Больше не спрашивать» не предлагает (SPEC-11 §4.12).
- Командная строка (T-08-18): вопроса там нет, поэтому `savekeeper-cli scan` решает по параметрам.
  - Явный `--llm cloud` — согласие на этот запуск, при любом `confirm_cloud_each_scan`. Конфиг не меняется. Начало файлов уходит, только если включён `allow_content_peek_cloud`.
  - `--llm local` с адресом вне этого компьютера согласием не считается: по команде не видно, что данные уйдут. Данные отправляются, только если `llm.mode` в конфиге тоже `local` и `confirm_cloud_each_scan = false`.
  - Без `--llm` действует конфиг: данные отправляются только при `confirm_cloud_each_scan = false`.
  - Во всех остальных случаях с получателем вне этого компьютера ничего не отправляется, в отчёте `llm.cloud_declined`.
- Перед отправкой каждого элемента выполняется **повторная** проверка (defense in depth): если в сериализованном JSON найдено `env.user_name`, `env.machine_name`, абсолютный путь (`[A-Za-z]:\\` вне `{DRIVE:X}`), email или строка, похожая на токен, элемент исключается и выдаётся issue `llm.privacy_blocked`. Функция `sk_llm::privacy::final_check(&str, &Environment) -> Result<(), PrivacyViolation>`. `PrivacyViolation { UserName, MachineName, AbsolutePath, Email, Token }` (сообщения без найденного текста). Проверяются версии текста (первое нарушение побеждает): сырой текст; текст с мягко раскодированными JSON-экранированиями (`\n`, `\"`, `\`, `\uXXXX` с суррогатными парами, одиночный суррогат → U+FFFD; работает и на невалидном JSON); при валидном JSON — каждая раскодированная строка, включая ключи; затем мягкое раскодирование повторяется на собственном результате (всего до 4 раундов или пока текст меняется) — ловит дважды экранированный текст (строка JSON, содержащая буквальный текст `\u004dax`, при пользователе `Max` → `UserName`). Только в сыром представлении `X:\` не считается путём, если `\` начинает JSON-экранирование, отличное от `\\` (`\n \r \t \b \f \" \/` или валидное `\uXXXX`, кроме `\u005C`): иначе `services:` + перевод строки давало бы ложное срабатывание; настоящие пути (`C:\\Users`, `C:\u005cUsers`) ловят раскодированные представления. Правила: `user_name`, затем `machine_name` — целым словом (соседние символы не Unicode-буквы/цифры), без учёта регистра, имена короче 2 символов игнорируются; путь — `[A-Za-z]:\` в любом месте, `[A-Za-z]:/` — только без ASCII-буквы/цифры перед буквой диска (URL вида `https://` не срабатывают); email и токен (≥ 24 символа `[A-Za-z0-9_-]`) — те же правила, что у `sk_core::privacy::redact`. Исключения правила токена (T-08-15), только при валидном JSON: в строке под ключом `path` серия вида `<имя>_<13 символов [a-z0-9]>` (имя семейства UWP-пакета) и `S-1-<число>(-<число>)+` (SID) — не токен (серия токена берётся целиком); в `ext` элемента массива `ext_histogram` правило токена не действует. В сыром и мягко раскодированных представлениях такая серия разрешена не больше раз, чем встречается в этих полях: та же серия в `sample_names`, под дублирующимся ключом или в невалидном JSON — `Token`. Остальные правила в этих полях действуют как прежде.
- Построение запроса: `summary_for_prompt(&FolderSummary) -> serde_json::Value` (§4.3, §5), `item_for_prompt(&ClassifyItem) -> Value` (`{id, summary, peek?, hint?}`), `user_message(&[ClassifyItem]) -> String` (компактный `{"items":[…]}`), `RequestPreview::new(&ClassifierInfo, &[ClassifyItem], est_cost_usd: Option<f64>)`; константы `MAX_NAME_CHARS = 120`, `MAX_SUMMARY_CHARS = 4_000`, `PREVIEW_SAMPLE_ITEMS = 3`. В `RequestPreview` `provider: String`, `total_bytes_to_send` — UTF-8 длина `user_message` по всем элементам без системного промпта, `est_cost_usd` передаёт вызывающий (цены — T-08-08); `final_check` превью не делает (нет `Environment`).
- Логи содержат только количество элементов, модель, длительность и usage, без содержимого запросов.
- Пример для Настроек (T-08-17): `sk_engine::preview_items(&ScanReport, &Config, LlmMode) -> Vec<serde_json::Value>` строит до 3 элементов тем же кодом, что фаза `Classify`, включая начало файлов, если оно разрешено. Нераспознанных папок нет → UI берёт `example_items()`.
  - Показываются папки, которые скан с пустым кэшем отправил бы первыми: после `final_check` и лимита `max_items_per_scan`, в порядке `path`. Режим — аргумент, `llm.mode` из конфига не учитывается; `Off` → пустой список.
  - Функция блокирующая, без сети и API-ключа: берёт `Environment::detect()` и `RealFs`; окружение не читается → пустой список. Начало файлов читается только у показанных папок, разрешение выбирается по получателю, неверный адрес считается чужим.
  - `example_items()` — 3 вымышленные папки из `data/example_items.json`, без `peek` и `hint`. UI показывает их через `item_for_prompt`.

### 4.9 Content peek (опционально)

- Включается `allow_content_peek` (local) и отдельно `allow_content_peek_cloud` (cloud). Оба по умолчанию `false`.
- Берутся до 3 файлов на папку: расширения `json ini cfg xml toml yaml yml conf txt`, размер ≤ 64 КБ, валидный UTF-8 (или UTF-16 LE с BOM → конвертация).
- Читаются первые 2 КБ, затем выполняется скраб секретов:
  - строки, где ключ совпадает с `(?i)(pass(word)?|pwd|secret|token|api[_-]?key|auth|cookie|session|private|bearer|credential)` → значение заменяется на `<redacted>`;
  - строки длиной ≥ 24 символов `[A-Za-z0-9+/=_-]` → `<redacted>`;
  - email, IPv4/IPv6, URL с user:pass → `<redacted>`;
  - затем `redact()` из SPEC-02 §4.2.
- `ContentPeek { file: String /* относительное имя */, head: String }`.
- Файлы из папок категории-кандидата `Credentials` и с расширениями из группы `credentials` (SPEC-07 §4.3.2) никогда не читаются.
- Детали (T-08-11):
  - API: `content_peek(fs: &dyn FsScanner, folder: &Path, candidate: Category, env: &Environment) -> Vec<ContentPeek>` (при `candidate = Credentials` ничего не читается), `scrub_secrets(&str, &Environment) -> String`, `is_secret_key(&str) -> bool`; константы `PEEK_EXTENSIONS`, `CREDENTIAL_EXTENSIONS` (копия списка SPEC-07 §4.3.2: `sk-llm` зависит только от `sk-core`; при изменении списка в SPEC-07 правится и здесь), `PEEK_MAX_FILES = 3`, `PEEK_MAX_FILE_BYTES = 64 KiB`, `PEEK_HEAD_BYTES = 2 KiB`, `LONG_RUN_MIN_LEN = 24`. Вызов из engine и флаги `allow_content_peek*` — T-08-12 (runner уже убирает peek по флагам).
  - Отбор файлов: только файлы непосредственно в `folder`, обычные (не reparse point, не cloud-only по метаданным; чтение только через `FsScanner::read_dir`/`read_head`, P1), размер ≤ 64 КБ, расширение без учёта регистра, сортировка по имени (без учёта регистра, затем точно) — стабильный кэш-ключ. Нечитаемый, не текст, с NUL или пустой после скраба файл → берётся следующий кандидат. UTF-8 BOM отбрасывается; символ, обрезанный лимитом 2 КБ, отбрасывается; UTF-16 без BOM отклоняется (NUL). `file` — имя после `redact()`, ≤ 120 символов. Нечитаемая папка → пустой список.
  - Порядок скраба: (0) нормализация → строки с ключом и inline-проход → пути → URL с user:pass (весь URL → `<redacted>`) → серии ≥ 24 символов `[A-Za-z0-9+/=_-]` → хвосты после экранирований → IPv4 → IPv6 → `redact()` (email — им же, правила как у `final_check`).
  - (0) Нормализация: записанные в файле `\uXXXX` (включая суррогатные пары) раскодируются, если перед `\` чётное число обратных слэшей и результат — не управляющий символ, не `"`, не `\` и не одиночный суррогат; затем все управляющие символы, кроме `\n`, `\r`, `\t`, → пробел.
  - Строки с ключом: «секретный ключ» — **содержит** слово из списка (без якорей, ASCII без учёта регистра). Строка может переносить состояние (XML / массив / блок) на следующие строки.
    - XML (строка начинается с `<` или продолжает секретный элемент): атрибуты с секретным именем; `value="…"` рядом с `key`/`name` с секретным значением; «секретный элемент» — не самозакрывающийся элемент с секретным именем тега или с секретным значением `key`/`name`: первый непустой текст после него редактируется, в том числе внутри дочернего (`<value>…</value>`), внутри `<![CDATA[…]]>` и на следующих строках; любой закрывающий тег завершает состояние; комментарии `<!-- -->` пропускаются.
    - Прочие строки — три правила вместе, диапазоны объединяются. JSON: каждая пара `"key": value` (строка — содержимое, скаляр — до `,}]`, закрытый массив — содержимое, открытый массив — остаток строки и следующие строки до `]`; `{` не трогается, пары внутри обрабатываются). Plain: первый `=`/`:` строки (пропуск, если ключ начинается с `"` или содержит `"{[,`); открытый `[` — следующие строки до `]`; `|`/`>` (с `+-` или цифрами) — следующие непустые строки с отступом больше, чем у строки ключа. Word: секретное первое слово, за которым пробел, а остаток не начинается с `=`/`:`, — остаток строки (кавычки сохраняются). Пустое значение не трогается; кавычки и завершающая запятая сохраняются.
    - Inline-проход по каждой строке: идентификатор `[A-Za-z0-9_.-]+`, содержащий ключевое слово, затем пробелы и `=`/`:` — значение до пробела или одного из `; & , " ' < > ( ) [ ] { }` (в кавычках — содержимое; после `Bearer`/`Basic` берётся и следующее слово); `::`, `==`, индикаторы блоков и уже стоящий `<redacted>` пропускаются. Ловит строки подключения, query-параметры, `--password=…`.
    - Пустое значение секретного ключа (`password:`, `password=`, JSON `"k":` в конце строки) работает как блок: редактируются следующие непустые строки с отступом больше, чем у строки ключа, и элементы `- ` того же отступа; конец — первая непустая строка с отступом не больше.
    - XML-тег на нескольких строках: открытый тег без `>` переносит состояние (секретность имени или родителя, секретное значение `key`/`name`) на следующие строки; там редактируются секретные атрибуты и `value="…"` рядом с таким `key`/`name`, после закрытия тега действует правило секретного элемента. Не тег, если после `<` не буква и не `_` (`<- note`, `a < b`); строка-продолжение без `=` и без `>` завершает состояние. Ограничение: `value` на строке раньше своего `key` не ловится.
    - TOML-многострочные строки: значение, открытое `"""`/`'''`, редактируется до закрывающего разделителя (возможно, на следующих строках); на одной строке — `"""<redacted>"""`.
    - Ключ в кавычках: пара `"key" = value` (TOML) наравне с `"key": value`; значение в `'…'` — содержимое. Объект под секретным ключом редактируется внутри скобок: `{<redacted>}` на одной строке, на нескольких — все строки до парной `}` (счёт вне строк); plain-правило так же для `key = {…}`. В объекте с `"key"`/`"name"`, чьё строковое значение секретно, редактируется и `"value"` (в том числе на следующих строках до `"value"` или `}`).
    - Избыточно (безопасная сторона): пустой секретный ключ, открывающий YAML-mapping (`auth:` с вложенными ключами), редактирует весь mapping; секретный объект редактирует все свои ключи.
  - Входной текст не вызывает паник (UTF-8-границы при любом вводе; тесты с fuzz-прогоном).
  - Скраб не слабее сырого представления `final_check` после JSON-сериализации: серия, начинающаяся сразу после `\n`/`\r`/`\t`, считается на 1 символ длиннее; `@domain` сразу после `\n`/`\r`/`\t` → `<redacted>`; `:` сразу после `\n`/`\r`/`\t`, за которым `\` или `/`, → `<redacted>`. Страховка: если сериализованный `{file, head}` не проходит `final_check`, файл пропускается и берётся следующий кандидат.
  - Известное избыточное редактирование (безопасная сторона): строки прозы, начинающиеся с ключевого слова («Session started …»), теряют остаток; первый текст внутри обёртки вида `<auth>` редактируется; строки вида `Name=3` длиной ≥ 24 целиком попадают под правило серий.
  - Пути: Known Folders из `env` → токен (самый длинный первым, без учёта регистра, на границе компонента; `\` в шаблоне совпадает с `/` или одним и более `\` — работает и на JSON-экранировании), оставшиеся `X:\` → `{DRIVE:X}\`, `X:/` → `{DRIVE:X}/` только без ASCII-буквы/цифры перед буквой диска (как в `final_check`). Без этого шага любой путь в peek блокировал бы элемент целиком.
  - IPv4: `a.b.c.d`, части 0..=255, не слиты с буквами/цифрами. IPv6: ≥ 2 `:` и hex-цифра, разбирается как `Ipv6Addr`, не слит. Одна завершающая `.`/`:` остаётся в тексте.

### 4.10 Хранение API-ключа

- Трейт `SecretStore { get(name) -> Option<SecretString>; set(name, value); delete(name) }`.
- Реализации: `CredentialManagerStore` (крейт `keyring`, Windows Credential Manager, target `SaveKeeper/anthropic_api_key`) и `EnvStore` (`api_key_env`). Порядок чтения: сначала `api_key_source`, затем другой источник как fallback.
- В портативном режиме ключ лежит в Credential Manager **текущего пользователя** и не переезжает с флешкой. UI это объясняет.
- Тип `secrecy::SecretString`: `Debug` не раскрывает значение, в заголовок подставляется только в момент запроса.
- Детали (T-08-09): `set`/`delete` возвращают `Result<(), SecretError>` (`ReadOnly | Unsupported | InvalidName | EmptyValue | Store(String)`, сообщения без значения). `get` даёт `None` для отсутствующего, пустого или нечитаемого ключа; ошибки чтения — warn без значения. Значения обрезаются (trim); `set` с пустым значением → `EmptyValue`; `delete` отсутствующего ключа → Ok. Имена — `[A-Za-z0-9_.-]{1,128}`, иначе `InvalidName`. Target `SaveKeeper/<name>` (`API_KEY_NAME = "anthropic_api_key"`, `CREDENTIAL_TARGET_PREFIX = "SaveKeeper/"`, service `CREDENTIAL_SERVICE = "SaveKeeper"`). Вне Windows `CredentialManagerStore::get` → None, запись → `Unsupported`. `EnvStore` только читает (`ReadOnly`), сопоставляет имя переменной (`for_cloud`: `API_KEY_NAME` → `api_key_env`) и не меняет окружение процесса (`with_values` — значения вместо окружения, для тестов). `FallbackStore::for_cloud(&CloudLlmConfig)` читает сначала `api_key_source`, затем другой источник; запись — в первое хранилище, допускающее запись. `ClassifyRunner::from_config` получает его как `&dyn SecretStore`. Провайдеры хранят ключ как `SecretString` (раскрывается только при построении заголовка); из `sk_llm` реэкспортируются `secrecy::{ExposeSecret, SecretString}`.
- `api_key_state` (T-08-17) проверяет источники в порядке `FallbackStore` и не возвращает значение ключа. JSON `ApiKeyState`: `{"kind": "none"}`, `{"kind": "stored"}`, `{"kind": "env_var", "name": "…"}`. Сохраняя ключ, приложение ставит `api_key_source = credential_manager`: иначе ключ из переменной среды остался бы главным (SPEC-11 §4.16).

### 4.11 Рекомендуемые модели (UI-подсказки)

| Провайдер | Модель | Когда |
|---|---|---|
| Ollama | `qwen2.5:7b-instruct` (по умолчанию) | GPU ≥ 6 ГБ VRAM |
| Ollama | `qwen2.5:3b-instruct`, `llama3.2:3b` | слабое железо / только CPU |
| Ollama | `qwen2.5:14b-instruct` | GPU ≥ 12 ГБ, лучшее качество |
| Ollama | `qwen3.5:9b` | GPU ≥ 8 ГБ, новее Qwen2.5; режим рассуждения выключается `think: false` (§4.2.1) |
| Ollama | `qwen3.5:4b` | GPU 4–6 ГБ |
| LM Studio / llama.cpp | любая instruct-модель с поддержкой JSON schema (GGUF Q4_K_M) | — |
| Anthropic | `claude-haiku-4-5` (по умолчанию) | дёшево и быстро |
| Anthropic | `claude-sonnet-5` | выше качество, ~2× дороже Haiku на вход |

Список хранится в `crates/sk-llm/data/recommended.yaml` и показывается в UI. Если модели нет
в Ollama, UI показывает команду `ollama pull <model>`. Программа сама модель не скачивает.
Формат `recommended.yaml`: `models[]` {`provider`: `ollama | openai_compat | anthropic`, `model?`, `default?`, `when`, `min_vram_gb?`}; текст UI — `llm.recommended.<when>` (`gpu_6gb`, `low_end`, `gpu_12gb`, `gpu_8gb_newer`, `gpu_4gb`, `json_schema`, `cheap_fast`, `higher_quality`). API: `recommended_models()`, `recommendations(ollama_models: Option<&[String]>) -> Vec<Recommendation { model, installed, pull_command }>` (`pull_command = "ollama pull <model>"` для каждой записи Ollama, не известной как установленная), `ollama_pull_command(model)`.

Проверка подключения для UI (FR-08-08, SPEC-11 `llm_health_check`): `llm_health(&LlmConfig, mode: LlmMode, &dyn SecretStore) -> LlmHealth` (`mode` заменяет `cfg.mode`; `off` клиента не строит; не возвращает ошибку) и `classifier_health(LlmMode, &dyn Classifier) -> LlmHealth`. `LlmHealth { mode, status: LlmHealthStatus, provider, model, is_local, latency_ms, server_version, pull_command, error }`, `LlmHealthStatus { Off, Ok, ModelMissing, Unreachable, NoApiKey, AuthFailed, Error }`: `ModelNotFound` или `!model_available` → `ModelMissing` (+ `pull_command` для Ollama); `Unreachable`/`Timeout` → `Unreachable`; `Auth` из health → `AuthFailed`, `Auth` при построении клиента → `NoApiKey`; прочее → `Error`. Текст UI — `llm.health.<status>`.

### 4.12 Батчинг, параллелизм, ретраи

- Порядок: dedupe по кэш-ключу → попадания в кэш → отбор (FR-08-06) → сортировка по `path` (детерминизм) → чанки по `max_batch`, дополнительно ограниченные ~12 000 символами входа на батч.
- Параллелизм: `futures::stream::iter(batches).buffer_unordered(max_concurrency)`.
- HTTP-ошибки (общие для провайдеров): 401/403 → `Auth`; 429 → `RateLimited` (`retry-after` в секундах, HTTP-дата игнорируется); 529 и любые 5xx → `Overloaded`; прочие 4xx → `BadResponse("HTTP n: <error ≤ 200 символов>")`; нет ответа модели или невалидный JSON → `BadResponse`. Пустой батч — без запроса; батч > `max_batch` → `BadResponse`. Тело ответа ограничено 16 МБ. Сообщения ошибок не содержат URL.
- Таймаут на запрос: `timeout_s` (минимум 1 с). Общий бюджет фазы: `max(60 с, 2 × n_batches × timeout_s / concurrency)`.
- Ретраи: до 3 попыток, экспоненциальный backoff `1 с, 2 с, 4 с` + jitter ±20%. При 429 используется `retry-after`, если он есть (но не более 60 с). Если за фазу 3 батча подряд завершились `Unreachable`/`Auth`, фаза прерывается, остальные элементы остаются `Unknown`, выдаётся issue `llm.provider_failed`.
- Прогресс: `Event::Progress { phase: Classify, done: items_done, total: Some(items_total), current: Some(app_guess or path) }`.
- Детали `ClassifyRunner` (T-08-10):
  - API: `from_config`, `new(Arc<dyn Classifier>, LlmCache, LlmConfig)`, `with_env(Environment)`, `info()`, `needs_cloud_confirmation()`, `preview`, `run`, `estimate_cost`; `no_api_key_issue() -> ScanIssue`, `selection_priority(&FolderSummary, OffsetDateTime) -> f64`; константы `MAX_BATCH_INPUT_CHARS = 12_000`, `MAX_PRIORITY_BYTES = 50 GiB`, `RECENCY_HALF_LIFE_DAYS = 365`, `MAX_RETRIES = 3`, `BACKOFF_BASE = 1 с`, `MAX_RETRY_AFTER = 60 с`, `MIN_PHASE_BUDGET = 60 с`, `MAX_PROVIDER_FAILURES = 3`, `ISSUE_SOURCE = "llm"`.
  - `with_env(env)` передаёт окружение скана для `final_check`; engine вызывает его **всегда** (T-08-12). Без него проверка идёт с пустыми именами (пути, email и токены ловятся). Проверка — после попаданий в кэш и до отбора; заблокированные элементы → issue `llm.privacy_blocked` {path, reason}. `reason` — код `PrivacyViolation::code()`: `user_name | machine_name | absolute_path | email | token`; текст для UI — `llm.privacy_reason.<code>`, аргумент `provider` в issues `llm.*` — `llm.provider.<provider>` (SPEC-11 §4.7).
  - `first_items(items, &Environment, max_items, count) -> Vec<ClassifyItem>` (T-08-17) — первые элементы, которые отправил бы `run`, без учёта кэша.
  - `with_preview(self, &[ClassifyItem]) -> (Self, RequestPreview)` (T-08-16): превью и runner, ограниченный им. `run` отправляет только элементы, учтённые в превью: заблокированный `final_check` элемент не заменяется следующим по приоритету. Не вошедшие в превью считаются в `skipped` issue `llm.limit_reached`. Обычный `preview` runner не ограничивает.
  - `from_config`: нет ключа при `mode = cloud` → `Err(LlmError::Auth)`, engine выдаёт `no_api_key_issue()`; cloud `kind = openai_compat` → `Err(Unreachable)` (внешний URL задаётся секцией `local`, §4.2.2); кэш не открылся → `llm.cache_error` в каждом `run`, кэширования нет. `from_config` синхронный и авто-детект (FR-08-09) не запускает — это UI / T-08-13.
  - Ретраи: 3 повтора после первой попытки (1/2/4 с ±20%) для `RateLimited`/`Overloaded`/`Timeout`/`Unreachable`. `BadResponse` не вида `HTTP n:` → один немедленный повтор, затем `llm.bad_json`. `HTTP n:`, `Auth`, `ModelNotFound`, `Refusal` не повторяются.
  - Отбор FR-08-06: приоритет = `min(total_bytes, 50 GiB) × 0.5^(age_days / 365)` по `newest_mtime`; без `newest_mtime` → 0; при равенстве — по path, затем по ключу. Лимит считается по уникальным кэш-ключам, оставшимся после кэша и проверки приватности; отброшенные → одна Info-issue `llm.limit_reached {limit, skipped}`.
  - Health в начале `run` для любого провайдера и только если есть что отправлять: `Unreachable`/`Timeout` → `llm.unreachable`; `ModelNotFound` или `model_available = false` → `llm.model_missing` (для Ollama с `command: "ollama pull <model>"`); `Auth` → `llm.auth_failed`; прочие ошибки → warn в лог, продолжаем.
  - Дополнительные ключи issue: `llm.request_failed`, `llm.truncated` (`max_tokens` на одном элементе), `llm.missing_result`, `llm.limit_reached`, `llm.cache_error`, `llm.phase_timeout`. Ошибки батчей сводятся в одну issue на ключ с `count` (и `error`, если есть), `source = "llm"`. `Event::Issue` runner не шлёт — это делает engine по `RunOutput`.
  - `preview` показывает то, что отправил бы `run` (dedupe, без попаданий в кэш, отбор, сортировка), без `final_check`.
  - Peek удаляется, если его не разрешает `allow_content_peek` (при `is_local`) или `allow_content_peek_cloud` (иначе).
  - Бюджет фазы — по `timeout_s` секции для `cfg.mode` (`local` при `off`); исчерпан → `llm.phase_timeout`.
  - «3 батча подряд» — 3 завершённых батча без результатов, закончившихся `Auth`/`Unreachable`; иной исход батча сбрасывает счётчик.
  - `results` — в порядке входа, без неуспешных элементов. При отмене частичные результаты батча в полёте отбрасываются; завершённые батчи уже в кэше (flush после каждого батча).

## 5. Ошибки и граничные случаи

| Ситуация | Поведение |
|---|---|
| `mode = local`, провайдер недоступен | Health-check в начале фазы → issue `llm.unreachable` (с подсказкой «запустите Ollama»), фаза пропускается. Скан успешен. |
| Модель не установлена в Ollama | issue `llm.model_missing` с командой `ollama pull`. |
| Нет API-ключа при `mode = cloud` | Фаза пропускается, issue `llm.no_api_key`. UI ведёт в настройки. |
| 401/403 | `Auth`, без ретраев, issue `llm.auth_failed`. |
| `stop_reason = max_tokens` | Батч делится пополам (рекурсивно до 1 элемента). |
| `stop_reason = refusal` | Элементы остаются `Unknown`, issue `llm.refusal`. |
| Модель вернула результат для чужого id | Игнорируется. |
| Два элемента с одинаковой сводкой (одна и та же структура у разных папок) | Один запрос, результат дублируется по id (кэш-ключ одинаковый). |
| Отмена посреди батча | Drop future, уже полученные результаты сохранены в кэш, `RunOutput` частичный. |
| Корпоративный прокси | `reqwest` уважает `HTTPS_PROXY`. Прокси обходится, если хост endpoint — loopback (127.0.0.0/8, `::1`, `localhost`). |
| Сводка слишком большая (например, длинные имена) | `sample_names` и `top_children[].name` обрезаются до 120 символов каждое. Общий лимит 4 000 символов на компактный JSON `summary` (`peek` и `hint` не считаются, у них свои лимиты §4.9). При превышении отбрасываются с конца элементы `sample_names`, затем `top_children`, затем `ext_histogram`. `path`, скаляры и `markers` не обрезаются, поэтому при очень длинном `path` (≈ 3 800+ символов) лимит может быть превышен. |

## 6. Тестирование

### 6.1 Unit
- Сериализация запроса для каждого провайдера — snapshot-тест тела (insta), без ключа.
- Enum схемы §4.5 совпадает с `Category` (итерация по всем вариантам).
- Отправляемая Anthropic-схема не содержит `minimum`/`maximum`/`maxLength`, и все объекты имеют `additionalProperties: false`.
- Валидация §4.6: clamp, NaN, неизвестная категория, плохие глобы, `..`, абсолютные пути, отсутствующие id.
- `final_check`: ловит имя пользователя, машину, `C:\Users\…`, email, токен.
- Скраб peek §4.9: пароли в INI/JSON/XML, длинные токены, UTF-16.
- Кэш: запись/чтение, последняя побеждает, битая строка, компакция атомарна, смена `PROMPT_VERSION` → промах.

### 6.2 Интеграционные (без сети)
- `wiremock`-сервер, эмулирующий Ollama, OpenAI-compat и Anthropic: успех, 429 с `retry-after`, 529, 500, невалидный JSON, `stop_reason: max_tokens`, `refusal`, таймаут. Проверяются ретраи, деление батча, issues и отмена за ≤ 1 с.
- `ClassifyRunner` + `MockClassifier`: лимит `max_items_per_scan`, приоритет отбора, детерминизм порядка, повторный прогон на 100% из кэша (0 запросов).
- Подтверждение облака (T-08-16; `sk-engine`, `MockClassifier` с `is_local = false`):
  - `true` → элементы отправлены; `false` и отсутствие hook → 0 вызовов и `llm.cloud_declined`;
  - hook вызван один раз за скан и не вызван при `confirm_cloud_each_scan = false`, при локальном провайдере и когда всё в кэше;
  - отмена во время ожидания → `Cancelled` за ≤ 1 с, 0 вызовов классификатора;
  - `peek_count` считает все отправляемые элементы, а не только `sample`.

### 6.3 Eval (ручной / nightly, с сетью)
- Набор: `fixtures/llm-eval/*.json` — ≥ 150 синтетических `FolderSummary` по реальным структурам папок + `expected_category` + `acceptable_categories` (например, `app_config|app_data`).
- Покрытие: ≥ 10 примеров на каждую категорию, кроме `unknown`, включая «ловушки» (большой кэш с `.json`, игра в `Documents`, Electron-приложение).
- Набор составляется вручную по реальным структурам папок известных программ и игр (без данных конкретного пользователя: имена, пути и даты синтетические). Бинарник `cargo run -p sk-llm --example eval -- --provider ollama --model qwen2.5:7b-instruct`. Выводит accuracy (строгую и по `acceptable`), confusion matrix, среднюю латентность и стоимость.
- Формат кейса: `{id, expected_category, acceptable_categories, expected_app?, must_not?, trap?, hint?, summary}`; `acceptable_categories` — только другие допустимые категории (ожидаемая допустима всегда); модели отправляются непрозрачные id (`item-NNN`). Пример `eval` вызывает `Classifier` напрямую без кэша, батчит как runner, повторяет один раз и делает `final_check` каждого запроса.
- Порог — NFR-08-02. Результаты фиксируются в `fixtures/llm-eval/RESULTS.md` при каждом изменении промпта.

## 7. Задачи

- [x] **T-08-01** — Каркас `sk-llm`: типы §4.1, `LlmError`, реэкспорт `LlmConfig` (тип и дефолты §4.4 реализуются в SPEC-01 T-01-04), `MockClassifier` под feature `mock` (§4.2.4). *Зависит:* T-02-01, T-01-04. *Готово, когда:* компилируется, unit-тесты mock.
- [x] **T-08-02** — Промпт `classify_v1.txt`, `PROMPT_VERSION`, JSON-схема §4.5 как константа + тест соответствия `Category`. *Зависит:* T-08-01.
- [x] **T-08-03** — Валидация и нормализация §4.6 + `apply_classification`. *Зависит:* T-08-01.
- [x] **T-08-04** — Приватность: `final_check`, построение `summary_for_prompt` (усечение дат, лимиты длины), `RequestPreview`. *Зависит:* T-02-04. *Готово, когда:* тесты §6.1.
- [x] **T-08-05** — Кэш JSONL §4.7. *Зависит:* T-08-04.
- [x] **T-08-06** — Провайдер Ollama + health + авто-детект. *Зависит:* T-08-02, T-08-03. *Готово, когда:* wiremock-тесты.
- [x] **T-08-07** — Провайдер OpenAI-compat + fallback на `json_object`. *Зависит:* T-08-06.
- [x] **T-08-08** — Провайдер Anthropic: тело §4.2.3, structured outputs, prompt caching, обработка `stop_reason`, 429/529/5xx, health через `/v1/models/{model}`, `UsageStats`, оценка стоимости. *Зависит:* T-08-02, T-08-03. *Готово, когда:* wiremock-тесты для всех кодов.
- [x] **T-08-09** — `SecretStore`: Credential Manager (`keyring`) + env, `secrecy`. *Готово, когда:* Windows-тест set/get/delete. Ключ не виден в `Debug` и логах.
- [x] **T-08-10** — `ClassifyRunner`: отбор, батчинг, `buffer_unordered`, ретраи с backoff, деление батча, прогресс, отмена, частичные результаты. *Зависит:* T-08-05, T-08-06. *Готово, когда:* интеграционные тесты §6.2.
- [x] **T-08-11** — Content peek + скраб секретов §4.9. *Зависит:* T-08-04.
- [x] **T-08-12** — Встраивание в `sk-engine` (фаза `Classify`), issues, события. *Зависит:* T-08-10, T-01-06.
- [x] **T-08-13** — `recommended.yaml` + API для UI: список рекомендаций, health, `ollama pull`-подсказка. *Зависит:* T-08-06.
- [x] **T-08-14** — Eval-набор (≥ 150 элементов) и `examples/eval`. Первые результаты в `RESULTS.md`. *Зависит:* T-08-06, T-08-08.
- [x] **T-08-15** — Ложные срабатывания `final_check` на путях Windows (найдено в T-08-14): правило токена (≥ 24 символа `[A-Za-z0-9_-]`) блокирует настоящие папки — имена семейств UWP-пакетов (`{LOCALAPPDATA}\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe`), папки по SID (`Microsoft\Protect\S-1-5-21-…`) и расширение `automaticdestinations-ms` (`Recent`); такие элементы всегда получают `llm.privacy_blocked`. Исключение: в поле `path` правило токена не действует на серию вида `<имя>_<13 символов publisher id [a-z0-9]>` и на SID `S-1-<число>(-<число>)+`, в `ext_histogram[].ext` — не действует; остальные правила (имя пользователя, машины, пути, email) — как прежде. Правило записать в §4.8. *Зависит:* T-08-04, T-08-14. *Готово, когда:* unit-тесты на эти три случая и на то, что настоящий токен в `path`/`sample_names` по-прежнему блокируется; соответствующие кейсы eval-набора вернуть к реальному виду.
- [x] **T-08-16** — `CloudConfirmation` и `ScanPipeline::with_cloud_confirmation` (SPEC-01 §4.4), `RequestPreview.peek_count`. Тексты ru/en: `llm.json` со всеми ключами `llm.*`, которые выдаёт `sk-llm` и `sk-engine`, и `evidence.llm`. *Зависит:* T-08-12. *Готово, когда:* тесты подтверждения §6.2 зелёные, у каждого ключа `llm.*` из Rust есть текст на двух языках.
- [x] **T-08-17** — `probe_server`, `endpoint_is_local`, `api_key_state`, `example_items`, `sk-engine::preview_items`. *Зависит:* T-08-09, T-08-12. *Готово, когда:* wiremock различает Ollama и OpenAI-совместимый сервер, пример совпадает с телом запроса фазы `Classify`.
- [ ] **T-08-18** — Согласие на отправку в `savekeeper-cli scan` (§4.8). Крейт `sk-cli`. *Зависит:* T-08-16, T-11-16. *Готово, когда:* тесты с `MockClassifier` на все сочетания `--llm` (нет, `cloud`, `local`), `llm.mode`, `confirm_cloud_each_scan` и адреса (этот компьютер, чужой): отправлено или 0 вызовов и `llm.cloud_declined`; файл конфига не меняется; справка `--llm` говорит, что `cloud` отправляет данные без вопроса.

## 8. Критерии приёмки

- [ ] При `mode = off` сетевой трафик от программы отсутствует (проверка: тест с `reqwest`-клиентом, который паникует при создании, и ручная проверка в Resource Monitor).
- [ ] Ни один отправленный запрос в eval-прогоне и в интеграционных тестах не содержит имени пользователя или машины (автоматическая проверка на wiremock).
- [ ] Повторный скан без изменений ФС делает 0 запросов к LLM.
- [ ] NFR-08-02 (accuracy) достигнут для обеих моделей по умолчанию.
- [ ] Отмена фазы `Classify` завершается ≤ 1 с.
- [ ] UI показывает превью и оценку стоимости перед облачной классификацией.

## 9. Открытые вопросы

- Скраб content peek (T-08-11) не покрывает: YAML-списки name/value (`- name: DB_PASSWORD` + `value: …`, env Kubernetes), `value` раньше `key` в XML-теге, `password: | # комментарий`, `set password …`, argv-массивы `["--token", "…"]`, `user:pass@host` без схемы, текст после самозакрывающегося `<password/>`. Peek по умолчанию выключен; расширить правила §4.9 до включения peek по умолчанию или для cloud.
- **Агентный режим (future, расширение SPEC-08):** модель с инструментами `list_dir(path_template)`, `read_head(file, 2KB)` исследует сложные папки сама. Требует tool use, лимитов на число шагов и более строгой приватности. В v1 не делаем.
- **Message Batches API** (50% скидка, асинхронно) подходит для фоновых сканов, но не для интерактивных. Рассмотреть для режима «глубокий анализ ночью».
- **Эмбеддинги** путей и сводок для кластеризации похожих папок и обучения на решениях пользователя: см. расширение SPEC-09.
- **Предложение к SPEC-01 §4.8.2:** заменить `"api_key_env"` на пару `api_key_source` + `api_key_env`, добавить `allow_content_peek_cloud`, `confirm_cloud_each_scan`, `min_confidence_to_apply`, `timeout_s`, `max_batch`, `max_concurrency` (§4.4).
- **Предложение к SPEC-01 §4.2:** добавить в зависимости `sk-llm` крейты `keyring`, `secrecy`, `wiremock` (dev).
- **Предложение к SPEC-02:** нужен ли `Evidence.message_args["importance"]`, чтобы SPEC-09 мог использовать `importance` от LLM? Альтернатива — отдельное поле `Evidence.importance: Option<f32>`. Предварительно: `message_args["importance"]` как строка с числом. SPEC-09 парсит её.
- Нужно ли давать LLM `hint` от эвристики, или это смещает ответ? Решить по результатам eval (A/B с hint и без).
- **Перенаправления HTTP:** клиент LLM следует перенаправлениям. Локальный сервер, ответивший 307/308 на запрос классификации, мог бы переслать описания папок на другой адрес, хотя `is_local = true`. Найдено при проверке T-08-17, поведение было и раньше. Предложение: отключить перенаправления для всех запросов к LLM отдельной задачей.
