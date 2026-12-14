---
title: Permissions
parent: Warehouse
grand_parent: Services
nav_order: 6
---

Warehouse's catalog entry in Gatehouse (`config/permissions.toml`): actions `read`, `write`; `resource_types = ["storage", "repository"]`. Templates: `viewer` grants `warehouse:read`, `editor` grants `read` and `write`.

## What is actually enforced

The code checks **only the `write` action** (and a wildcard role) for the blanket grant, plus audience membership, plus the per-storage and per-repository rules. Apart from those, the registry token and the two listings for Gatehouse (`/api/v1/storages`, `/api/v1/repositories`), no handler tests `warehouse:read`: a token has `warehouse` in its audience when its holder has any grant on warehouse (or a wildcard role), and that is all reading needs.

| Area | Read | Write |
|---|---|---|
| Crates | nothing; or, with `CRATES_REQUIRE_AUTH_FOR_READS=true`, any valid realm identity (audience `warehouse`) | `warehouse:write` (publish, yank, unyank, owner changes); a crate with owners also needs an owner or an admin |
| Docker | a registry token whose scope allows `pull` for the repository | a registry token whose scope allows `push` |
| Files, static storage | any valid realm identity | `warehouse:write` |
| Files, dynamic storage | owner, wildcard role, or `warehouse:storage:<name>:read` | owner, wildcard role, or `warehouse:storage:<name>:write` |
| Files, administration (`POST/PATCH/DELETE /api/v1/files...`) | | `warehouse:write` |
| Artifacts, rivets | any valid realm identity | `warehouse:write` |
| `/admin/*` | | `warehouse:write` |
| Management API (`/ui/api`) | any session | `warehouse:write` for crate, artifact and rivet yank, Docker image delete, storage create/edit/delete, file delete; a crate with owners also needs an owner or an admin |

`Claims::can("warehouse", "write")` is true for a token whose `scope` lists `warehouse:write` or a wildcard role (`admin`, `service`). `RequireWrite` checks the action against the service name of this process (`SERVICE_NAME`, `warehouse` in all deployments).

The management API's storage list (`GET /ui/api/files/storages`) is not filtered per storage: every session sees the names, owners, quotas and usage of all dynamic storages and the root directories of the static ones.

## Dynamic storage rule (`routers/files/authz.rs`)

`can_on_storage(claims, config, storage, action)`: true when authentication is disabled; false without claims; else true when the token has a wildcard role, or `storage.owner == claims.sub`, or `claims.can("warehouse", "storage:<name>:<action>")` with `action` `read` or `write`. A grant is written `warehouse:storage:<name>:read` in Gatehouse. Note `Claims::can` compares the action string exactly, so there is no implication from `write` to `read`: a writer who should also read needs both entries. The blanket `warehouse:read`/`write` does **not** apply to dynamic storages. Provisioning (`POST/PATCH/DELETE /api/v1/files...`) uses `has_blanket`: `warehouse:write` only.

Static storages (`FILE_STORAGES`, no owner), `can_on_static(claims, config, storage, action)`: true when authentication is disabled; false without claims; else true for a wildcard role, the blanket grant for the action (`warehouse:read` reads every fixed storage, `warehouse:write` writes every one), or `warehouse:storage:<name>:<action>` for this storage. Whoever may write may also read (the blanket `write`, or the grant `warehouse:storage:<name>:write`). So a fixed storage is shared by default, as before, and the per-storage grant gives someone access to one fixed storage without the blanket ones; a grant for another storage, or for a dynamic one, opens nothing here. Machine clients (`lectern-warehouse`, `conveyor-publish`) hold the `service` role and are unaffected. Reading is still behind `Auth` (a valid token), and a person with a Warehouse audience but no grant at all can no longer read fixed storages.

## Share links

A share link opens one file, or one directory with everything below it, **without signing in** (`GET /share/{token}`). The token is the whole credential: 256 random bits, kept in the `shares` table and looked up by token alone. Nothing about the link is guessable, and withdrawing it ends it at once.

| Who | May |
|---|---|
| Make a link | someone with **write** access to the storage: the owner of a dynamic storage, a holder of `warehouse:storage:<name>:write`, and for a fixed storage the blanket `warehouse:write` or the grant for it. Reading is not publishing. |
| See links | their own; every link for the blanket `warehouse:write` or a wildcard role |
| Withdraw a link | its creator; the blanket `warehouse:write` or a wildcard role |
| Open a link | anyone who has it |

What a link reaches is exactly what it names: a file link serves that file and nothing else; a directory link serves the directory, its files and the directories inside, at any depth, and nothing outside it. `..`, absolute paths and (for a fixed storage) symlinks that lead out of the shared directory are refused, and so is everything for a token nobody made: a missing link, a withdrawn one and a storage that is gone all answer the same plain 404. A link goes with its storage (a dynamic storage deleting removes its links first, so a new storage of the same name never inherits them) and with its creator's account. Files are sent as downloads; the listing page and `inline=1` (images, audio, video, PDF, plain text) are sent with `X-Content-Type-Options: nosniff`, a restrictive `Content-Security-Policy` and `Referrer-Policy: no-referrer`; an HTML or SVG file is never shown in place, so a shared file cannot run script on this origin.

A link stays valid until it is withdrawn: there is no expiry. Whoever holds the link can pass it on, so treat it as a secret. The file browser makes and lists links (the link-icon buttons and the *Shared links* panel). `PUBLIC_URL` is the address links are handed out with (for example `https://host/warehouse`); without it the service uses the request's `X-Forwarded-Proto`/`X-Forwarded-Host`/`Host`, and the ingress must route `/<BASE_PATH>/share` to the service.

## Path rules (files API)

Applies to the `path` query of `GET|HEAD|PUT|DELETE /api/v1/files/{storage}/file` and the `prefix` of listings.

* Storage names: non-empty, ASCII letters, digits, `-`, `_` (`valid_storage_name`).
* `relative(path)`: empty or blank gives `400 path is required`; any byte below `0x20` or `0x7f` gives `403 path contains invalid characters`; components are walked: normal parts kept, `.` skipped, `..` gives `403 path must not contain `..``, a root or drive prefix gives `403 path must be relative to the storage`; a result with no components is `400`. `..` is rejected, never normalised.
* Static storages additionally pass `confined`: the target (or its nearest existing ancestor) is canonicalised, following every symlink, and must stay under the canonical storage root, else `403 path resolves outside the storage` (`prefix resolves outside the storage` for listings).
* Dynamic storages: the same lexical rules; the path is a database key (`storage_files.path`), never a filesystem path.
* Other validators: crate names 1 to 64 of `[A-Za-z0-9_-]`; crate versions 1 to 64 of `[A-Za-z0-9.+-]`; artifact programs reverse-DNS segments `[A-Za-z_][A-Za-z0-9_]*` up to 255 characters; artifact filenames one component up to 255 characters without `/`, `\`, NUL or control characters; rivet names DNS-1123 labels, versions semver; Docker repository names: non-empty, no `\`, all path components normal (no `.`, `..`, root); Docker tags: one normal component; digests exactly `sha256:` plus 64 hex digits.

## Docker authorisation in detail

1. Client calls `/v2/...` without a token: `401` with `WWW-Authenticate: Bearer realm="<SERVICE_REALM>",service="<SERVICE_NAME>"`.
2. Client calls `GET /token?service=<SERVICE_NAME>&scope=repository:<repo>:pull,push` with Basic credentials; the realm user must exist and the password match (`UserDb::validate`). The issued token's `scope` is the request narrowed to the user's grants: `pull` needs `warehouse:read` or `warehouse:write`, every other action (`push`, `delete`, `*`) needs `warehouse:write`, or the [repository grant](#repository-grants) for that one repository; entries left with no action are dropped (a user with no warehouse grant gets an empty scope and can reach nothing). `registry:catalog:*` is granted to whoever holds the blanket grant; someone with repository grants alone gets their repositories in its place. With auth off the scope is as requested. No scope at all is read as a request for the catalog (`docker` when that leaves nothing).
3. `WarehouseAuth` checks, for `/v2/<repo>/(blobs|manifests|tags/list)...`, that some scope entry has type `repository`, repository equal to the path's (or `*`) and an action list containing the needed action (`pull` for GET/HEAD, `push` for POST/PATCH/PUT/DELETE) or `*`. `/v2/` and paths with no repository are not scope-checked. `/v2/_catalog` lists every repository to a token with `registry:catalog:*`, and otherwise only those its scope may pull.
4. Failed authentications are counted per client (first `X-Forwarded-For` entry, else `unknown`): after `MAX_AUTH_FAILURES_PER_MINUTE` (default 30) within `AUTH_FAILURE_WINDOW_SECONDS` (default 60), answer `429` (`DENIED`, `too many authentication attempts`); a success clears the count. In-process only.

Consequence: a realm user can pull or push only if their warehouse grants allow it.

## Repository grants

`warehouse:repository:<name>:read` pulls one Docker repository, `warehouse:repository:<name>:write` also pushes to it and deletes from it, for someone without the blanket grant (or with `warehouse:read` alone, to let them push to one repository). The name is exact: no prefixes and no `*`. They apply to the registry protocol only, not to the management API or page.

Blobs and manifests are stored once for all repositories, so what such a grant allows is also limited to what the repository **holds**: what was uploaded, mounted or pushed through it (noted in `<name>/_links/<hex>`), and everything its tags reach. The token marks these actions with a `held-only:<name>:<actions>` entry, and `WarehouseAuth` then:

* answers 404 for a blob or manifest the repository does not hold, as if it were not in the registry;
* mounts a blob from another repository only if the token may pull that one and it holds the blob (otherwise an ordinary upload starts);
* refuses a manifest that names content the repository does not hold (400 `MANIFEST_BLOB_UNKNOWN`);
* requires the bytes to be sent when completing an upload, even for a blob already stored;
* on a manifest delete, keeps the stored manifest if another repository holds it.

## Crate ownership

Every change to a crate needs `warehouse:write`. On top of that:

* The publisher of a new crate is recorded as its first owner.
* A crate with owners is published, yanked, unyanked and given owners by an owner or an admin (a wildcard role) only. Only an admin may remove the last owner.
* A crate without owners (published before they were recorded) is open to every writer; only an admin may give it owners.

## Cargo clients

Cargo sends the configured token verbatim as `Authorization`; store it as `Bearer <realm access token>` (`cargo login --registry <name>`). With `auth-required` advertised (reads protected) Cargo sends it on every request. A token from Gatehouse's `client_credentials` or `app_token` grant works (audience `warehouse`).
