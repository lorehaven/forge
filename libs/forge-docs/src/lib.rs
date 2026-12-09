#![allow(clippy::doc_markdown)]
//! What the services that read a person's documents share: [`extract`] (a file to labelled text), [`chunk`] (text to pieces
//! a model can read), [`fetch`] (a public web page, safely) and [`llm`] (the models Switchboard runs: chat, embeddings and
//! vision over the OpenAI-style API).

pub mod chunk;
pub mod extract;
pub mod fetch;
pub mod llm;
