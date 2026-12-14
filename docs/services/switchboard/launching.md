---
title: Launching
parent: Switchboard
grand_parent: Services
nav_order: 9
---

Sources: `service/src/routers/instances/{backend,native,kubernetes,mock,types,launch,stop,reaper}.rs`.

## Backends

`INFERENCE_MANAGEMENT_MODE` (case-insensitive): `kubernetes` or `k8s` selects Kubernetes, `mock` the mock, anything else (including unset) `native`. **The configured backend is never replaced by another one.** If the Kubernetes client cannot be created (`Client::infer`), the service logs the reason and starts with an `unavailable` backend: listing, launching and stopping fail with that reason, the models registry keeps working, and `/api/v1/inference/capabilities` reports `"backend": "unavailable"`. Fix the service account or kubeconfig and restart. The same field otherwise names what is running instances: `native`, `kubernetes` or `mock`. The backend is created once at start (`Initializing instance management in <mode> mode`). The trait `InstanceBackend` has `list_instances`, `launch_instance`, `stop_instance` and `restore_next` (default: nothing to restore).

### Inference engine

Each launch runs one of two engines: `bellows` (the Vulkan engine, the default) or `vllm`. `Engine::for_launch` takes the request's `engine` (trimmed, case-insensitive; blank is absent), else `$SWITCHBOARD_DEFAULT_ENGINE`, else `bellows`. Both launch handlers answer `400` with the reason as plain text, before the engine is asked, for an unknown engine (`unknown engine ...`), bellows with `device` cpu (`bellows needs a GPU (Vulkan): launch CPU instances with vLLM`) or bellows with a `quantization` other than `fp8`, `compressed-tensors`, `awq`, `awq_marlin`. bellows takes vLLM's arguments below; it runs a non-bf16 `--dtype` in bf16 with a note in its log.

### Launch request to engine arguments

Common to native and Kubernetes (`serve_args` / `launch_args`), in this order, each only when the field is set:

| Request field | Argument |
|---|---|
| `quantization` | `--quantization <v>` |
| `dtype` | `--dtype <v>` |
| `device` (not cpu/gpu/auto/default/empty) | `--device <v>` |
| `limit_mm_per_prompt` | `--limit-mm-per-prompt <v>` |
| `max_num_seqs` | `--max-num-seqs <n>` |
| `max_model_len` | `--max-model-len <n>` |
| `gpu_memory_utilization` (not for CPU) | `--gpu-memory-utilization <v with 2 decimals>` |
| `enable_prefix_caching` | `--enable-prefix-caching` |
| `enable_tool_calling` | `--enable-auto-tool-choice --tool-call-parser hermes` |
| `task` | `embed`/`embedding`: `--runner pooling --convert embed`; `classify`: `--runner pooling --convert classify`; `generate`: `--runner generate`; other: `--runner <value>` |

Native prefix: `<binary> serve <model> --host <host> --port <port>`, where the binary is `$BELLOWS_BINARY` (default `bellows`) or `$VLLM_BINARY` (default `vllm`). Kubernetes prefix: `--model <model> --host 0.0.0.0 --port <port>` (GPU image's API server) or `<model> --host 0.0.0.0 --port <port>` (CPU image). CPU is chosen when `device` equals `cpu` (any case, trimmed); it is not passed to vLLM (`--device cpu` is rejected by current vLLM).

### Native

`launch_instance`: finds the first port at or above `port` that no non-terminating launch record claims and that `TcpListener::bind((host, port))` accepts (error `no free port available starting from <port>`); opens the log file `$INFERENCE_LOG_DIR/<YYYYmmddTHHMMSS>-<model with / as __>-<port>.log` (default directory `dist/inference_logs`) for stdout and stderr; spawns the engine's binary in its own process group with stdin closed (for CPU launches also `VLLM_CPU_KVCACHE_SPACE=<gib>`); renames the log to `...-pid-<pid>.log`; records the launch under the key `<model with / as -- >-<port>`; waits 1.2 seconds; if the process has already exited, stores the last 40 log lines as `last_error` and returns an error (`<engine> exited during startup with status ... Log: ...`, which the API turns into the key `api_error_instance_launch_failed`). On success it returns an instance with id `pid-<pid>`, namespace `native`, status `starting`.

`list_instances` scans `/proc/<pid>/cmdline` for command lines with a program named `vllm`, `$VLLM_BINARY` or `$BELLOWS_BINARY` (compared by file name) directly followed by `serve` (the engine is bellows when it is `$BELLOWS_BINARY`) and rebuilds the instance from the arguments (`--host`, `--port`, `--quantization`, `--dtype`, `--limit-mm-per-prompt`, `--max-model-len`, `--gpu-memory-utilization`, `--enable-prefix-caching`, `--enable-auto-tool-choice`, `--convert`/`--runner`/`--task`, `--device`), so instances survive a restart of Switchboard. Status: a process launched by this run is `starting` until its log contains `Started server process [<pid>]`, then `running`; any other process is `running`. A stopped instance stays in the listing as `terminating` for up to 15 seconds.

`stop_instance(pid-N)`: marks the record terminating and runs `kill -TERM N`; error `Failed to kill process N`. An id that does not start with `pid-` is `Invalid instance id: <id>`.

### Kubernetes

Pod name `<engine>-<model lowercased, every run of characters other than a-z and 0-9 as one ->-<port>` (so a Hub id, a name with `_`, or a GGUF file path, which bellows loads by path, all give a valid name) (`bellows-...` or `vllm-...`), at most 63 characters; longer names are truncated with an 8-hex-digit hash (`<engine>-<truncated>-<hash>-<port>`). The pod is created in `req.namespace` or the backend's namespace (`INFERENCE_K8S_NAMESPACE`, else the service-account namespace file, else `default`), with a `ClusterIP` service of the same name owned by the pod (selector label `inference-pod-name`).

Pod labels: `app=inference`, `app.kubernetes.io/managed-by=switchboard`, `inference-model` (model with `/` as `--`, other characters a label cannot hold as `-`, trimmed to start and end with a letter or digit; over 63 characters, an 8-hex-digit hash of the model, `-`, and the model's last characters: for a GGUF path, its file name), `inference-port`, `inference-pod-name`. Annotations hold the launch parameters (`inference-model`, `inference-quantization`, `inference-dtype`, `inference-limit-mm-per-prompt`, `inference-max-model-len`, `inference-gpu-memory-utilization`, `inference-enable-prefix-caching`, `inference-enable-tool-calling`, `inference-task`, `inference-device`) and the engine (`inference-engine`: `bellows` or `vllm`; a pod without it is vLLM); `list_instances` reads instances back from them. Pods launched before the rename carry `app=vllm` and `vllm-*` keys instead: every read falls back to `vllm-<field>`, the restorer keeps such a pod's labels and recreates its service with the `vllm-pod-name` selector, so they keep running and routing until they are relaunched. The managed set is the selector `app.kubernetes.io/managed-by=switchboard` (old and new pods). Spec: one container `server`, `restartPolicy: Never`, `hostIPC: true` (vLLM only), readiness probe `GET /health` on the port (initial delay 5 s, period 5 s, timeout 3 s), env `HF_HUB_OFFLINE=1`.

| Path | Image | Mounts and settings |
|---|---|---|
| GPU (vLLM) | `$VLLM_IMAGE`, default `rocm/vllm:latest` (AMD; the resource key contains `amd` or is `none`) else `vllm/vllm-openai:latest` | command `/opt/venv/bin/python -m vllm.entrypoints.openai.api_server`; `privileged: true`; resource limit `<INFERENCE_K8S_GPU_RESOURCE, default amd.com/gpu>: 1` (none when the key is empty or `none`); hostPath mounts `/dev/kfd`, `/dev/dri`; AMD: `$VLLM_VENV_PATH` (default `/mnt/dev/vllm/vllm-venv`) at `/opt/venv`, `$VLLM_ROCM_PATH` (default `/opt/rocm`), `$VLLM_CACHE_PATH` (default `/mnt/dev/vllm/cache`) at `/root/.cache/vllm`; env `VLLM_WORKER_MULTIPROC_METHOD=spawn`, `VLLM_TARGET_DEVICE=rocm`, and `HSA_OVERRIDE_GFX_VERSION` when set in Switchboard's environment |
| bellows | `$BELLOWS_IMAGE` (required) | command `bellows serve`; `privileged: true` and `runAsUser: 0` (no GPU device plugin: the render nodes need privilege, and the HF cache is root-only); resource limit as for GPU; hostPath `/dev/dri` only (Vulkan: no `/dev/kfd`, venv, ROCm or vLLM cache); env `HF_HUB_OFFLINE=1`, `HF_HOME=/root/.cache/huggingface`; HF cache mounted read-only |
| CPU (vLLM) | `$VLLM_CPU_IMAGE`, default `vllm/vllm-openai-cpu:latest-x86_64` | capability `SYS_NICE`, no GPU resource, env `VLLM_CPU_KVCACHE_SPACE` (default 4) and `VLLM_CPU_OMP_THREADS_BIND` if set |
| both | | HF cache `$HF_CACHE_PATH` (default `/mnt/dev/huggingface/cache`) at `/root/.cache/huggingface`; every directory of `HF_ROOTS` and `GGUF_ROOTS` read-only at the same path |

Returned instance: id `pod:<namespace>:<pod name>`, host `<pod>.<namespace>.svc.cluster.local`, status `starting`. `stop_instance` deletes the pod (ids `pod:<ns>:<name>` or the older `pod-<name>` in the default namespace; anything else is `Invalid instance id for kubernetes: <id>`).

### Mock

An in-process map. Launch returns id `mock-<epoch millis>`, namespace `req.namespace` or `default`, status `running`. Stop of an unknown id is the error `Instance <id> not found`, which the API turns into `404`.

## Background tasks

* Reaper (`spawn_reaper`, every 30 s, all backends): stops every instance whose status is exactly `Failed` (the raw pod phase of a crashed Kubernetes pod; a `restartPolicy: Never` pod would otherwise block relaunching the model with "already exists"). Native and mock never report `Failed`.
* Restorer (`spawn_restorer`, every 30 s; only the Kubernetes backend implements `restore_next`): if no managed pod is still loading (status `starting` and younger than 1200 s), picks the first (by name) pod whose status is `completed` or `interrupted` (what a machine reboot leaves: phase `Succeeded`, or `Failed` with reason `Shutdown`, `Terminated` or `UnexpectedAdmissionError`), deletes the pod and its service, waits for the pod to vanish, recreates both from the old pod's spec, labels and annotations. The annotation `inference-restarts` (read from `vllm-restarts` on an old pod, which the new pod drops) counts consecutive restarts; it resets to 1 when the old container ran at least 600 s; above 5 the pod is left as it is and `restorer: <ns>/<name> keeps stopping; giving up after 5 restarts` is logged.
* Model sync (`start_sync_job`, every 60 s): see [Models and GPU sizing](gpu-sizing.md).

## Not implemented

No proxying of inference requests, no log endpoint (the native log path is returned as `log_path`), no restart/start endpoint, no GPU lease or reservation across instances.
