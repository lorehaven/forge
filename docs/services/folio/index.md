---
title: Folio
parent: Services
nav_order: 17
---

Folio turns documents into study material. A person adds sources (PDF, Word, PowerPoint, Markdown, text, HTML, a web address, a picture of text) to a *set*; the models Switchboard runs read them and make a summary, notes, flashcards, quizzes, a glossary and a mind map. Flashcards are scheduled with spaced repetition (SM-2), quizzes and timed exams over several sets report the weak topics, and a chat answers questions from the set's sources with the passages cited. A set can be shared as a read-only link, which others can copy into their own library. Each person has one library; every query is scoped to the account name in the token.

## Crates

| Crate | Path | Role |
|---|---|---|
| `folio-core` | `services/folio/core` | Wire types, prompts and parsers of the model's answers, the grounding check, SM-2, exam shuffling, day arithmetic, mind-map layout. No I/O. |
| `forge-docs` | `libs/forge-docs` | Text out of documents (`extract`), chunking, SSRF-safe page fetch, the `llm::Model` trait over Switchboard's OpenAI-style API. |
| `folio-app` | `services/folio/app` | Screens (`quench-ui`); every call goes through `api` over a `Host` the page installs. |
| `folio-web` | `services/folio/web` | `wasm32` module: `fetch` host, the service prefix from the page's address. |
| `folio` | `services/folio/service` | The server: store, API, background workers, SSO and page routes. Binary `folio-service`. |

The foundry catalog module `folio` (schema `folio`, needs `pgvector`) owns the tables.

## How a material is made

1. A source is read in the background (`worker`): text is extracted, cut into chunks with a locator (page, heading), and each chunk is embedded (`Qwen3-Embedding-0.6B`, 1024 dimensions). A source that fails says why and can be retried.
2. One confirmation makes everything: adding documents opens a dialog (files, a web address, pasted text), and confirming (`POST /sets/{s}/generate`) queues a summary, notes, flashcards, a quiz, a glossary and a mind map, or makes the ones the set has again. A material is a job (`queued` → `running` → `ready`/`failed`) that waits until the set's documents are read, and reports `progress` (percent) and `step` for the bar the pages show; each one can be regenerated alone. The chunks are shown to the model as numbered excerpts, in windows of about 7000 characters; a document of more than 6 windows is read once, with one prompt per window (up to `FOLIO_MAX_CONDENSE`, default 600 windows) that returns its key points, flashcards, terms and questions together; the materials are drawn from that pass, so every part of a book contributes and a regeneration soon after (the pass is kept 45 minutes) draws other items without asking the model again. The points are merged in rounds until one prompt carries them, once for the summary, notes and mind map together. Bibliographies, copyright pages, front matter and tables of contents are left out. A shorter document is read window by window, at most `FOLIO_MAX_WINDOWS` (default 40) windows spread over it, shifted by the material's id so a regeneration reads other parts. Every item is held to its excerpt: the words must be backed by it, figures in an answer must appear in it, and items that are only partly backed (`FOLIO_VERIFY=0` turns this off) are shown to the model once more with their excerpt; those it says the excerpt does not state are dropped and counted. Windows are asked `FOLIO_LANES` (default 3) at a time (three times that in the one pass), `FOLIO_MATERIAL_WORKERS` (default 2) materials are written at once, and no more than `LLM_INFLIGHT` (default 8) requests are with the model at any moment, because an engine given more answers each more slowly until they time out. A request that times out is not asked again.
3. The model answers in JSON against a schema (guided decoding; a plain-prompt fallback when the server refuses the schema). Every card, term and question must name the excerpt it rests on, and a lexical check drops what the excerpt does not support; the count dropped is shown. A bad answer is sent back once with what was wrong.
4. An exam is written for each attempt, not drawn from the quiz: asking for one (`POST /exams`) queues an attempt that the exam worker fills with questions written from a shuffled sample of the chosen sets' text (weak topics are named in the prompt on request), so no two attempts are alike. The attempt page shows the progress and starts when it is `ready`; a failure says why.
4a. A short answer is marked by the model against the answer the document gives, at once in a quiz and when the exam ends (feedback says what was missing); the student's own mark overrules it. Without a model the student marks it.
5. The chat embeds the question (rewritten to stand alone when there is history), takes the nearest chunks (a keyword fallback covers a set without vectors), and answers with `[n]` citations that point at the passages.

## Facts

* Foreman: HTTPS 19443, redirect 19080, `BASE_PATH=/folio`; the client is at `/folio/ui/home`, a set at `/folio/ui/s/<set>` (its overview: a card for each place) and `/folio/ui/s/<set>/<tab>`; the places of an open set are in the side panel, a quiz or exam at `/folio/ui/a/<attempt>`, the set's exams at `.../s/<set>/exam`, a shared set at `/folio/ui/shared/<token>/<tab>`. Gatehouse clients `folio` (`CLIENT_SECRET_FOLIO`), `folio-switchboard` (`CLIENT_SECRET_FOLIO_SWITCHBOARD`, the models).
* Environment: `FOLIO_MODEL` and `FOLIO_EMBEDDING_MODEL` pick the models Switchboard runs.
* Tests: `FOLIO_TEST_DATABASE_URL` (module installed with foundry) enables the API tests against Postgres; they run the whole pipeline with a fake model.

## API (`/api/v1`, behind `Auth`)

| Route | Needs |
|---|---|
| `GET /me`, `GET /sets`, `GET /sets/{s}`, `GET .../sources/{x}/text`, `GET .../materials/{m}[/questions]`, `GET .../cards`, `GET .../study`, `POST .../chat`, attempts | `read` |
| `POST /sets`, `PUT/DELETE /sets/{s}`, sources (`POST .../sources` multipart `file`, `POST .../source-text`, `DELETE`, `POST .../retry`), `POST .../generate`, `POST .../materials`, `.../regenerate`, `DELETE`, cards (`POST`, `PUT`, `DELETE`), shares (`POST/GET .../shares`, `DELETE /shares/{token}`), `POST /shared/{token}/copy`, `POST /exams` (the models write it) | `write` |
| `GET /shared/{token}` (and its materials, questions, cards) | `read`; the token is the capability |

A set that is not the caller's answers 404, not 403.

## Permissions

`folio:read` studies, `folio:write` adds and changes. Both are in the `editor` template, `read` in `viewer`.

## Limits

* Scanned PDFs have no text layer and are refused: `quench-pdf` extracts text only. Send the pages as pictures instead (needs a model with vision).
* An upload may weigh `FOLIO_MAX_UPLOAD_MB` (default 300); the ingress in front of the service must allow as much.
* The chat answers from the set's own sources only; it does not browse.
* Audio (lectures, podcasts) is not read, and nothing is exported to Anki or CSV.
