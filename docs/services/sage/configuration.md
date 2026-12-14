---
title: Configuration
parent: Sage
grand_parent: Services
nav_order: 2
---

Platform variables (`BASE_PATH`, `SERVER_*`, `SERVICE_NAME`, `SERVICE_AUTH_ENABLED`, `GATEHOUSE_*`, `AUTH_*`, `REDIS_URL`, `RUST_LOG`, `LOG_*`, `DATABASE_URL`, `ALLOW_IN_MEMORY_DB`, `DB_POOL_MAX_SIZE`) are in [Common service runtime](../common-runtime.md). Variables marked "SAGE_ or plain" are read through `ConfigLoader::new("SAGE")`: `SAGE_<X>` first, then `<X>`. The service has no config file besides the system prompt, and no `FEATURE_*` flags.

## Service and dependencies

| Variable | Default | Where | Meaning |
|---|---|---|---|
| `SWITCHBOARD_URL` | `http://switchboard-service:8080` | `clients/switchboard.rs`, `startup/mod.rs` | Switchboard origin including its base path. Readiness waits on `{SWITCHBOARD_URL}/health/ready`. |
| `GATEHOUSE_URL` | none | `clients/switchboard.rs` | Required here too: the token endpoint for the Switchboard client is `{GATEHOUSE_URL}/api/v1/token`. Startup panics if it or the secret is empty. |
| `CLIENT_SECRET_SAGE_SWITCHBOARD` | none | `clients/switchboard.rs` | Secret of the client `sage-switchboard` (client credentials). Required (panic). Names only. |
| `SWITCHBOARD_TLS_VERIFY` | `true` | `clients/switchboard.rs` | Verify Switchboard's and Gatehouse's certificates for that client. |
| `VLLM_TLS_VERIFY` | `true` | `clients/vllm.rs` | The vLLM calls use plain `http://` URLs; the flag configures the shared HTTP client. |
| `SKIP_SWITCHBOARD_CHECK` | unset | `startup/validate.rs` | `true` skips the connectivity check at start. |
| `DB_SCHEMA` | `sage` | `main.rs` and every query | `main` sets it to `sage` when unset. Interpolated into SQL unchecked. |
| `WEB_DIR` | `web` | `forge-web` | Directory of `app.wasm`. |

## Models and chat

SAGE_ or plain: see [Models](models.md) for the semantics.

| Variable | Default | Meaning |
|---|---|---|
| `SAGE_DEFAULT_MODELS` | `[{"name": "qwen2.5-coder:7b"}]` | Models Sage waits for and shows; Switchboard keeps them running (`SWITCHBOARD_DEFAULT_MODELS`). |
| `SAGE_SUPPORTED_MODELS` | `qwen*, *-instruct, llama*` | Glob patterns of models that are launched, waited for and offered. |
| `SAGE_CAPABILITY_PROFILE` | `web_assistant` | `web_assistant`, `code_assistant`, `cli_agent`. |
| `SAGE_SYSTEM_PROMPT_PATH` | `config/system_prompt.txt` | System prompt file; a tool section is appended. |
| `SAGE_SEARCH_PROVIDER` / `SEARCH_PROVIDER` | `duckduckgo` | Default provider (see the note in Models). |
| `BRAVE_SEARCH_API_KEY` | none | Enables `brave`. A blank value counts as not set. (The startup check reads this name too.) |
| `SERPAPI_API_KEY` | none | Enables `serpapi` (metered). A blank value counts as not set. |
| `TAVILY_API_KEY` | none | Enables `tavily` (metered). A blank value counts as not set. |
| `SAGE_SHOP_SITES` | `x-kom.pl,komputronik.pl` | Shops searched for offers in Poland ([Grounding](grounding.md)). |
| `SAGE_QUOTA_TAVILY` | `900` | Searches a month `tavily` may answer (free plan: 1 000). |
| `SAGE_QUOTA_SERPAPI` | `200` | Searches a month `serpapi` may answer (free plan: 250). |
| `SAGE_SEARCH_ESCALATE` | `tavily,serpapi` | Metered providers of the cascade, best first ([Tools](tools.md#the-cascade-and-the-quotas)). |
| `SEARXNG_INSTANCE_URL` | `https://searxng.be` | SearXNG endpoint. |
| `SEARXNG_CACHE_TTL_SECS` | `600` | How long a SearXNG answer is reused for the same query (case and padding ignored); `0` turns the cache off. Up to 256 queries are kept. |
| `FILE_OPS_BASE_PATH` | `.` | Root of the `file_ops` tool. |

## Token budgets

Model tokens a person or a capability profile may spend in a calendar month (UTC). Nothing is refused unless a limit is set; usage is counted either way, in the `token_usage` table (migration `0006-token-usage`).

| Variable | Default | Meaning |
|---|---|---|
| `SAGE_BUDGET_USER_TOKENS` | none | Limit for each person. |
| `SAGE_BUDGET_USERS` | none | `name=tokens,...`: limits for named people, replacing the one above; `0` means none for that person. |
| `SAGE_BUDGET_PROFILES` | none | `profile=tokens,...`: limit on everything spent with a capability profile, by everyone together. |

A turn is refused before it starts, with an `error` event (`api_error_budget_user`, `api_error_budget_profile`, or `api_error_budget_unavailable` when the usage cannot be read); `POST /api/v1/chat` answers `429` with the same codes. What is counted: the prompt sent and the answer received, **estimated** at three characters a token (vLLM's stream carries no usage). Not counted: the model calls Sage makes on its own (search planning, fact checking, titles, memories), and the answers of `POST /api/v1/chat`. Turns already running are not stopped, so a month can end slightly over its limit.

## Grounding

`SAGE_GROUNDED`, `SAGE_GROUNDED_MAX_QUERIES`, `SAGE_GROUNDED_FETCH_PAGES`, `SAGE_GROUNDED_PASSAGES`, `SAGE_GROUNDED_MAX_CHARS`, `SAGE_GROUNDED_TIMEOUT_SECS`, `SAGE_GROUNDED_VERIFY`, `SAGE_GROUNDED_VERIFIER_MODEL`, `SAGE_GROUNDED_VERIFY_TIMEOUT_SECS`, `SAGE_GROUNDED_CITE_REPAIR`, `SAGE_GROUNDED_LANG_REPAIR`, `SAGE_GROUNDED_WIKIPEDIA`, `SAGE_GROUNDED_MIN_SCORE`, `SAGE_GROUNDED_RERANK_MODEL`, `SAGE_GROUNDED_RERANK_TOP`, `SAGE_FETCH_ALLOW_PRIVATE`, `WIKIPEDIA_API_BASE`, `SAGE_SEARCH_FALLBACK`: table in [Grounding](grounding.md). Read at each request, not cached.

## Files and retrieval

| Variable | Default | Meaning |
|---|---|---|
| `SAGE_FILE_MAX_SIZE_MB` | 25 | Upload limit in MiB. |
| `SAGE_MAX_FILES_PER_SCOPE` | 50 | Files per conversation or project. |
| `SAGE_CHUNK_SIZE_TOKENS` | 512 | Chunk size. |
| `SAGE_CHUNK_OVERLAP_TOKENS` | 50 | Overlap. |
| `SAGE_EMBEDDING_MODEL` | `Qwen/Qwen3-Embedding-0.6B` | Embedding model name as Switchboard lists it; empty disables embedding. |
| `SAGE_EMBEDDING_BATCH_SIZE` | 32 | Texts per embeddings call. |
| `SAGE_EMBEDDING_DIMENSION` | 1024 | Expected vector length; must equal the column's `vector(N)`. |
| `SAGE_EMBEDDING_QUERY_INSTRUCTION` | "Given a search query, retrieve relevant passages from the uploaded documents" | Wraps a query before embedding; empty embeds verbatim. |
| `SAGE_RAG_AUTO_INJECT` | `true` | Inject excerpts into the prompt. |
| `SAGE_RAG_TOP_K` | 4 | Chunks fetched. |
| `SAGE_RAG_SIMILARITY_THRESHOLD` | 0.35 | Minimum cosine similarity. |
| `SAGE_RAG_MAX_CONTEXT_CHARS` | 2000 | Excerpt budget. |
| `SAGE_IMAGES_ENABLED` | `true` | Accept and send images. Parsed as a boolean (`true`/`false`); other text means true. |
| `SAGE_MAX_IMAGES_PER_REQUEST` | 2 | Images per model request. |
| `SAGE_IMAGE_TOKEN_ESTIMATE` | 1024 | Prompt-budget cost per image. |

Numbers that fail to parse fall back to the default. Under foreman, `FORGE_SKIP_MODELS` in foreman's environment sets `SAGE_DEFAULT_MODELS=[]` and `SWITCHBOARD_DEFAULT_MODELS=[]`.

## Secrets

`CLIENT_SECRET_SAGE_SWITCHBOARD`, `GATEHOUSE_CLIENT_SECRET`, `BRAVE_SEARCH_API_KEY`, `SERPAPI_API_KEY`, `TAVILY_API_KEY`. Names only.
