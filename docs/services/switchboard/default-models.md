---
title: Default models
parent: Switchboard
grand_parent: Services
nav_order: 10
---

The models Switchboard keeps running without anyone asking. Source: `service/src/routers/instances/defaults.rs`.

Services that use models (Sage, Folio) only ask Switchboard which instances are up. None of them starts the models, so none depends on another for them: Folio works with Sage down, as long as Switchboard has launched the models.

## Setting

`SWITCHBOARD_DEFAULT_MODELS`: a JSON array of objects (one object, or a bare model name, is also accepted; empty means none; unparsable JSON logs `Failed to parse SWITCHBOARD_DEFAULT_MODELS as JSON` and means none). Nothing is started, and no monitor runs, when the list is empty. Each object:

| Key | Type | Becomes, in the launch request |
|---|---|---|
| `name` (required) | string | `model` |
| `gpu_utilization` | number | `gpu_memory_utilization` |
| `context_len` | integer | `max_model_len` |
| `quant` | string | `quantization` |
| `dtype` | string | `dtype` |
| `limit_mm` | string | `limit_mm_per_prompt` (e.g. `{"image": 4}`) |
| `max_num_seqs` | integer | `max_num_seqs` |
| `enable_tool_calling` | boolean, default false | `enable_tool_calling` |
| `task` | string | `task` (`embed` makes an embedding instance) |
| `device` | string | `device` |
| `engine` | string | `engine` (none: `SWITCHBOARD_DEFAULT_ENGINE`) |

The request always carries `host` `0.0.0.0`, `port` 8000, no namespace and `enable_prefix_caching` false, and is checked like a launch through the API (`Engine::for_launch`: a model the engine refuses is logged and not retried that tick). The keys are the ones Sage's `SAGE_DEFAULT_MODELS` always used, so one value can feed both; Sage reads only `name`, to show the models and wait for them.

## The monitor

Every 10 seconds (`spawn_defaults`, started with the reaper and the restorer):

1. List the backend's instances. On failure: log and skip the tick.
2. Forget the failed attempts of every default model that has a `running` instance.
3. Choose the next model: none while any instance is `starting` (models load one at a time so they do not compete for GPU memory); otherwise the first default model with fewer than 12 attempts and no instance in `running`, `starting` or `completed`.
4. Count an attempt and launch it. After the twelfth attempt (two minutes: an old pod of the same model may still be terminating after an update, and the new one is refused until it is gone) the model is skipped so the others can start; it is retried once it has been seen `running`.

A `completed` pod (left by a machine reboot) counts as covering its model: the restorer brings those back, and launching a second pod of the same name would only be refused. A `failed` one is removed by the reaper and then launched again.

## What it does not do

Switchboard does not stop the default models when it shuts down or restarts, and nothing stops them but `DELETE /api/v1/inference/instances/{id}`. (Sage used to stop its models on its own shutdown, `SAGE_STOP_MODELS_ON_SHUTDOWN`; that setting is gone.)
