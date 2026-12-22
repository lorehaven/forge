---
title: Phone sign-in
parent: Gatehouse
grand_parent: Services
nav_order: 9
---

An additional way to sign in: approve on an enrolled phone instead of typing a password. **The password login and the authenticator code are unchanged and stay available.** Nothing here turns them off.

Status (2026-12-21): the server side and the browser screens (the "Sign in with your phone" page at `/ui/login/phone`, and the Phones panel on the account page) are built and tested against stand-ins. The Android phone app ([Signet](../signet/index.md)) is built, and the forge apps (Sage, Daybook, Forklift, Hoist, Songbook, Scriptorium) have a "Sign in with your phone" button that uses it. See [What is not built](#what-is-not-built) for what has not been tried.

## How it works

1. **Enrolling a phone, once.** A signed-in person asks for a phone to be added (`POST /api/v1/me/devices/enrol`) and **types the password again**. Gatehouse returns a one-time code (120 seconds) as a link and QR code. The phone makes an Ed25519 key pair, keeps the private half, and sends the code, the public half and a signature by the private half over `forge-phone-enrol/v1\n<origin>\n<code>\n<public key>` (`POST /api/v1/phone/enrol`). Gatehouse stores the public key in `auth.devices`, writes an audit entry and mails a notice to the confirmed address (kind `phone-added`). At most 5 phones per account.
2. **Signing in.** A screen (browser, desktop app) asks `POST /api/v1/auth/phone/start` and gets a challenge: a public **id** (in the QR code), a **number** of two digits and a **poll secret** of 256 random bits. Only the id is in the QR code. The number and the secret are shown to / kept by that screen alone.
3. **Answering.** The phone opens the QR link, reads `GET /api/v1/auth/phone/challenges/{id}` (who asks: the client address and browser Gatehouse saw, a nonce; **not** the number or the secret) and shows it. The person types the number from the screen they are signing in on and confirms with their fingerprint. The phone signs and sends `POST /api/v1/auth/phone/respond`.
4. **Collecting.** The screen polls `POST /api/v1/auth/phone/redeem` (tokens, for apps) or `POST /ui/login/phone/redeem` (cookies, for browsers) with the id and the secret: `202 pending`, `403 denied`, `404 gone`, or `200` with the session.

What the phone signs for an answer, byte for byte (fields joined by `\n`, no trailing newline):

```text
forge-phone-signin/v1
<Gatehouse's public origin, from configuration>
<device id>
<challenge id>
<challenge nonce>
approve | deny
<the two digits; empty for deny>
```

## Links, and what the phone refuses

The links are `forge-phone://signin?c=<id>&o=<origin>&p=<path prefix>` and `forge-phone://enrol?code=<code>&o=<origin>&p=<path prefix>` (the `link` of the API, which the apps open directly). The QR codes carry a **web address** of the server instead, `<origin><prefix>/ui/phone/open?l=<the link, percent-encoded>`, because many camera apps open a web address but not a link of another scheme: the camera opens that page in the browser, and its **Open Signet** button opens the link. The page is public; it shows the button only for a link of exactly those two shapes (the phone app checks the link again, and refuses one for another server). The signed bytes, the request bodies, the link format and the rules for names, identifiers and origins live in one crate, `libs/phone-signin-wire`, used by Gatehouse and by the phone app's logic (`services/signet/core`), so the two cannot disagree. A test in Gatehouse runs the app's code against the real handlers: it reads an enrolment link, enrols, reads a sign-in link, answers, and a browser collects a session.

The phone app's own rules (`signet-core`, with tests): a phone belongs to **one server** and refuses a sign-in link for any other origin or path (a hostile link cannot make it talk to, or sign for, another server); an enrolment link never signs anybody in; the challenge the server shows must be the one in the link; the number must be exactly two digits, and a denial carries none; the key's seed never appears in debug output; everything Gatehouse sends back (id, name) is checked to be plain before it is kept.

## The phone app (`services/signet`)

Android only, drawn by the native renderer (no WebView). Crates: `signet-core` (the logic above), `signet-app` (the screens: set up / add this phone? / someone is signing in / outcome), `signet-surface` (the program: storage, network on worker threads) and `android/` (Kotlin: `SignetPlugin`). The system camera reads the QR code and opens the app through the `forge-phone://` link; the app has no camera code of its own.

The key: a fresh Ed25519 seed per enrolment, encrypted by an **Android Keystore AES key that can only be used right after a fingerprint or screen-lock confirmation, once per confirmation** (`setUserAuthenticationRequired`, timeout 0, biometric-strong or device credential). Only the encrypted seed is stored (`device.json`, readable by the app only). Signing means the app asks the Keystore to open the seed, the system asks the person, and the seed exists in memory only for that answer. Adding a fingerprint or removing the screen lock destroys the key; the phone is then added again (a password sign-in is enough to do that). The app needs Android 11 or later and a screen lock; it says so when there is none.

Run on the emulator (Pixel 8, screen-lock PIN as the confirmation): the camera-style links open the app; adding asks first and names the server; the Keystore prompt appears; a stand-in Gatehouse verified the enrolment proof and the sign-in signature that came out of the sealed key; a link for another server is refused without any network call. **Not tried:** a real fingerprint, a real phone, a real camera scan, the real Gatehouse.

## The properties, and the tests that pin them

Each property below is covered by tests in `services/gatehouse/service/tests/unit/phone_tests.rs` (the logic) and `api_phone_tests.rs` (the HTTP handlers). They were also checked by **mutation**: each guard named in the table (the signature check, the number check, the secret check, the single-use takes, the expiry, the revoked-device and account checks, the password at enrolment, the rate limits, the redirect check and the rest, about 30 changes in all) was removed or inverted in turn in `src/phone/mod.rs` and `src/api/phone.rs`, and the suite had to fail. The first round let four of them through (a wrong secret could still see a waiting or denied challenge, failures did not add up per client, a browser could ask for an app session); tests were added for each and the round was repeated until none survived. This shows the tests notice those changes, not that no other flaw exists.

| Property | How | Pinned by |
|---|---|---|
| A stolen database cannot sign anybody in | only public keys are stored | design; `DeviceRow` has no secret |
| A forged answer fails | Ed25519 verified against the stored key | `a_signature_by_some_other_key_is_refused_and_does_not_burn_the_challenge`, `a_device_id_that_is_not_the_signers_is_refused` |
| A signature is useless elsewhere | signed over server origin, device, challenge id and nonce | `a_signature_cannot_be_reused_on_another_challenge`, `a_signature_made_for_another_server_is_refused`, `the_signed_message_names_every_part_in_order` |
| An answer cannot be turned into another | decision and number are in the signed bytes | `the_decision_and_the_number_are_covered_by_the_signature` |
| One approval, one session | the challenge is taken atomically; the approval is taken atomically | `two_answers_to_one_challenge_cannot_both_win`, `two_screens_racing_for_one_approval_cannot_both_have_it`, `an_approved_challenge_is_collected_once_by_whoever_started_it` |
| Only the screen that started collects | 256-bit secret kept as a SHA-256 hash, compared in constant time, checked before anything is taken | `the_id_alone_collects_nothing_and_a_wrong_secret_does_not_spend_the_approval`, `a_secret_from_another_challenge_does_not_collect`, `somebody_with_only_the_id_learns_nothing_about_a_waiting_or_denied_challenge` |
| Junk cannot destroy a real answer | the challenge is only read until the signature has verified | `a_signature_by_some_other_key_is_refused_and_does_not_burn_the_challenge` |
| No blind approval | the number is shown only to the asking screen; one wrong number voids the challenge | `a_wrong_number_voids_the_challenge`, `what_the_phone_may_see_does_not_include_the_number_or_the_secret` |
| Short life | 120 s, checked on the record itself as well as by the store | `an_old_challenge_cannot_be_answered_or_collected` |
| Revocation and account state are honoured twice | when answering and again when the session is made; revoking a phone ends the sessions it started | `a_revoked_device_is_refused`, `a_disabled_account_is_refused`, `an_unconfirmed_address_is_refused_like_at_the_password_login`, `a_phone_revoked_after_approving_but_before_collecting_signs_nobody_in`, `an_account_disabled_after_approving_but_before_collecting_signs_nobody_in`, `a_phone_signs_a_browser_in_and_revoking_it_ends_that_session` |
| Adding a phone is hard for a thief of a session | session with a login behind it **and** the password again; wrong passwords count toward the account lockout | `adding_a_phone_needs_the_password_again_a_real_session_and_a_sane_name`, `wrong_passwords_at_enrolment_count_toward_the_account_lockout` |
| Enrolment proves possession of the key | signature by the new key over the code; a bad proof does not spend the code; one key, one account | `an_enrolment_needs_proof_that_the_phone_holds_the_key_and_a_bad_proof_keeps_the_code`, `a_key_cannot_be_enrolled_twice_not_even_on_another_account`, `an_enrolment_code_is_no_good_to_somebody_without_the_key_even_in_the_open_route` |
| An enrolment signature is no sign-in signature and the reverse | context strings differ | `a_sign_in_signature_is_no_enrolment_proof` |
| Nothing injects into the signed text or a cache key | ids are URL-safe tokens only | `identifiers_cannot_carry_separators`, `malformed_answers_are_invalid_not_a_panic` |
| Open redirects are not possible | the redirect goes through the same validation as the password login | `the_browser_collects_cookies_and_a_safe_redirect` |
| A browser cannot ask for a 90-day app session | the `client` is ignored on the cookie route | `a_browser_cannot_ask_for_an_app_session` |
| Guessing is bounded | rate limits (below) | `one_client_cannot_open_challenges_without_end`, `polling_is_bounded_per_challenge`, `forged_answers_run_into_a_limit_and_then_even_the_real_phone_waits`, `forged_answers_across_many_devices_still_add_up_for_the_client` |

## Threat model

| Threat | Answer |
|---|---|
| Attacker has the QR code / challenge id | Cannot collect (needs the secret), cannot answer (needs a phone key), cannot burn it with bad answers. Can see who asked, which is not secret. |
| Attacker guesses the number | One attempt per challenge, and only a holder of a phone key can attempt at all. |
| Attacker holds the database | Learns public keys and hashes of short-lived secrets. Cannot sign in. |
| Replay of a captured answer | Bound to one challenge id and nonce; the challenge is spent. |
| Stolen session adds an attacker's phone | Needs the password again; wrong tries lock the account; the account holder is mailed. |
| Lost or stolen phone | Revoke it on the account page or through the API: the phone is refused and its sessions end. The phone's key never leaves it, and the app requires a fingerprint to use it (the phone app). |
| Password-lockout abuse | Someone locking the account by wrong passwords does not lock the phone out, and a phone sign-in does not reset the lockout counter. |
| Brute force of the open routes | Rate limits: start 20 per 10 min per client; looking 120 per 10 min; polling 100 per 120 s per challenge and 600 per 10 min per client; failed answers feed the shared failed-sign-in bucket (30 per 10 min per client) and a per-device one (10 per 10 min); enrolment 10 per hour per account and 30 per hour per client. Fails closed if the counter store is down. |
| **Relay phishing** | **Not prevented.** A fake site can start a real challenge and show its QR code and number to a victim, who then approves it. The number only proves that the person is looking at the screen that started the challenge, not that the screen is a site they meant to be on. What is done: the phone shows the address and browser of the asker (which is the attacker's server, not the person's own device), the challenge lasts two minutes, the approval needs a fingerprint, and the account holder can see `phone-signin` entries in the audit log. Only passkeys (WebAuthn, bound to the site's name) close this; they are the better answer if it matters, and a possible later addition. |
| Compromised or rooted phone | The key is a software Ed25519 key sealed by a hardware-backed key that needs the fingerprint, so malware that can run as the app while it is unlocked can sign. Revoke the phone. |
| Admin accounts | `GATEHOUSE_REQUIRE_ADMIN_MFA` still wants the authenticator code for the `admin` role; a phone sign-in does not satisfy it yet. |

## Limits and configuration

The limits are not configurable (see `ratelimit::policy`); a challenge and an enrolment code last 120 seconds; at most 5 phones per account. The public origin signed into every message is the same as for mailed links: `PUBLIC_BASE_URL`, else the origin of `GATEHOUSE_URL`. **The phone and Gatehouse must agree on it**, or every answer fails.

## Data

`auth.devices` (migration `0014-devices`, module `auth` 0.2.5): `id`, `username` (cascades with the account), `name`, `public_key` (unique), `created_at`, `last_used_at`, `revoked_at`. Challenges, approvals, enrolment codes and the list of sessions each phone started live in the cache store under the prefix `forge-phone`, always with a lifetime.

## Lost phone

The person removes it on the account page (Phones) or an administrator with `edit-user` presses **Remove all** next to *Phones that sign in* on the user's page (`POST /ui/admin/users/{username}/phones/revoke`). Every phone of the person is revoked and every session those phones started ends; it is audited as `phone-revoke`. The person can add a new phone after signing in with the password.

## The phone app as the authenticator

[Signet](../signet/index.md) also makes time-based one-time codes, so it can be the authenticator for Gatehouse's own two-factor sign-in (and other services'): the *Set up two-factor authentication* page links the `otpauth://` address (**Open in an authenticator app on this device**) next to the QR code, and the app takes it from there. Phone sign-in itself still does not count as a second factor for `GATEHOUSE_REQUIRE_ADMIN_MFA` (see above).

## What is not built

- The browser screens were opened in a headless Chromium against a real Gatehouse (the QR, the number, the phone's approval, the cookies), not in a phone's browser. The page the QR code opens (`/ui/phone/open`) is tested as a screen and as a route, not yet with a real camera app: until Signet is installed its button leads nowhere.
- Anything beyond the Android phone app as it stands: it is built (`services/signet`), but only run on an emulator against a stand-in server that checks the signatures, not on a real phone, not against the real Gatehouse, and not as a signed release. There is no iPhone app.
- The apps' phone button has been tested with stand-in servers and as screens, not on a device. It shows the number to type and, on Android, an "Open the phone app" button (the `share` plugin's `link` method, an `ACTION_VIEW` for the `forge-phone://` link); the Kotlin side of that button was not compiled or run on a device. The `200` of `redeem` carries the user name next to the tokens, and the apps keep it as after a password sign-in. The card's words come in the five languages (en-US, pl-PL, de-DE, fr-FR, es-ES) from the app's language or, if it has none, the system's (`QUENCH_LANGUAGE`, set by the Android host).
- Putting Gatehouse in front of the other homecloud web services.
- A run against a real Redis and a real phone. The unit tests use in-memory stores; `auth.devices` was applied to a real Postgres 18 from the migration files and `tests/pg_models.rs` round-trips a device there (the unique key is refused, revocation is stored).
