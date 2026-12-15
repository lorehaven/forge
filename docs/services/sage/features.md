---
title: Features
parent: Sage
grand_parent: Services
nav_order: 13
---

What a person can do in Sage beyond sending a message, with the rules behind each feature. Routes are in the [API](api.md); tables in [Data](data.md).

## Instructions

Two kinds of standing instructions, both free text:

* Personal: `GET /api/v1/settings` and `POST /api/v1/settings/instructions` (table `user_settings`). They apply to every chat of the person.
* Project: `POST /api/v1/projects/{id}/instructions` (`projects.instructions`). They apply to the chats of that project and are added after the personal ones.
* Deleting a project: `DELETE /api/v1/projects/{id}` (owner only) removes the project with its chats, the links of those chats and its files; the sidebar button "Delete project" asks for a confirmation that says so. There is no way to keep the chats.

`personal_context` (`routers/turns.rs`) builds one block for the system prompt from the instructions and the memory. Instructions are never part of a shared chat.

## Artifacts and canvas

A fenced block in an answer can be an artifact: `html`, `svg`, `markdown` or `mermaid` (a block without a language is sniffed). The block gets an "Open preview" button; the canvas opens beside the chat with the tabs Preview and Code, a version stepper, Copy, Download (file name by kind: `html`, `svg`, `md`, `mmd`), "Use in chat" (puts the edited code back into the composer) and a print view that is the browser's "save as PDF".

* The page runs in an iframe with `sandbox="allow-scripts"` (no same-origin, no forms, no top navigation) that loads the static `GET /ui/assets/sandbox.html`; the page text is handed over with `postMessage` by `shell.js`. The sandbox page has a restrictive CSP, so a page cannot reach the network.
* Changes: the model may answer with an edit block ```` ```edit:<lang> ```` holding `<<<<<<< SEARCH`, `=======` and `>>>>>>> REPLACE`. Sage looks for the SEARCH text exactly, then line by line ignoring whitespace; an edit that matches nothing is not applied. The versions of an artifact are the whole blocks and the edits that applied, in order; `‹ ›` steps through them. The system prompt (`config/system_prompt.txt`, section ARTIFACTS) tells the model to send the whole file when it is shorter than about 60 lines.
* Streaming: while a block streams, the canvas follows it on the Code tab (closing it is respected); when the turn ends the newest version is shown.
* Diagrams: `mermaid` is drawn by Sage's own renderer (`sage-core::diagram`) to escaped SVG. Supported: `flowchart` / `graph` (nodes with `[]`, `()`, `{}`, labelled edges, layered layout with back edges), `sequenceDiagram` and `pie`. Other types show a short message page and stay readable as code.

## Export

Each conversation exports to Markdown or JSON (a download) and to PDF (the print view of the browser). The JSON file holds the title, the day and the active branch's messages, each with its role, text, time, sources and the names of its attached files; ids and the files themselves stay in Sage.

## Sharing

`POST /api/v1/conversations/{id}/share` stores a snapshot of the active branch (roles and text only; no files, sources, instructions or memory) under a random 32-hex token and returns it. The link is `{base}/ui/shared/{token}`: a read-only HTML page without scripts, in the visitor's language (`Accept-Language`: en, de, es, fr, pl), with `content-security-policy: default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `x-robots-tag: noindex, nofollow`, `referrer-policy: no-referrer` and `cache-control: no-store`. `GET /api/v1/shared/{token}` gives the same snapshot as JSON. Neither needs a sign-in.

* Later messages are not included. "Update link" (`POST` again) keeps the token and replaces the snapshot.
* Stopping (`DELETE .../share`, or `POST /api/v1/shares/delete` for several) makes the link answer `404` at once; so does deleting the chat.
* `GET /api/v1/shares` lists a person's links; the sidebar's Shared links dialog selects and stops several.

## Memory

Sage remembers short facts about the person across chats (table `memories`; at most 60 facts of at most 240 characters). They go into the system prompt as a fenced `### MEMORY` block that the model is told to treat as data. The person controls it in the Memory dialog: add (`POST /api/v1/memories`), forget one or several, switch off (`POST /api/v1/memories/switch`; off stops learning and leaves the block out, the facts stay).

While memory is on, a background call after each finished answer (`memory::learn`, constrained JSON `{facts: [...]}`, 25 s limit, not after a stopped answer) asks the answering model what is worth remembering: things the person said about themselves that stay true for months, at most 3, none already known, no secrets or sensitive details unless asked to remember them. Most exchanges add nothing; a trivial habit usually is not kept, "I am a Rust developer" is. The log line `memory: N new fact(s) from reply ...` shows each attempt. The model is asked only when the message says something about the person (first person: I, my, we, mam, jestem: `memory::speaks_about_self`); a plain question such as "best vegan restaurants in Gdańsk?" teaches nothing, and the prompt says that a topic asked about is not an interest. Nothing is learned from a message that tries to override the rules (`memory::looks_like_override`: a verb such as ignore, forget or override next to instructions, rules or prompt, in English or Polish), and the learning prompt forbids storing requests to change how the assistant works.

## Removing things in bulk

The sidebar's Select mode ticks chats and deletes them with one confirmation that names the count (`POST /api/v1/conversations-delete`; chats of other people and unknown ids are skipped; their share links go too). The route is `conversations-delete` because `/conversations/delete` would collide with `/conversations/{id}`. Links and memories have the same pattern: `POST /api/v1/shares/delete` and `POST /api/v1/memories/delete`.

## Stopping and renaming

The Stop button (`POST /api/v1/turns/{id}/stop`) ends a running turn; the text written so far is kept. A conversation can be renamed (`POST /api/v1/conversations/{id}/rename`) and searched by title and message text (`GET /api/v1/search/conversations?q=`).
