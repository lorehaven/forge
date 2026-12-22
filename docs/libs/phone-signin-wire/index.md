---
title: phone-signin-wire
parent: Libraries
permalink: /libs/phone-signin-wire/
---

`phone-signin-wire` is what a phone and Gatehouse agree on for [phone sign-in](../../services/gatehouse/phone-signin.md): shared by the server and the phone app so the bytes one signs are the bytes the other checks. No I/O and no cryptography.

* Constants: `SIGNIN_CONTEXT` (`forge-phone-signin/v1`), `ENROL_CONTEXT` (`forge-phone-enrol/v1`), `SCHEME` (`forge-phone`), `MAX_NAME_LEN`.
* `signin_message(origin, device_id, challenge_id, nonce, decision, number)` and `enrol_message(origin, code, public_key)`: the signed bytes, with the fields joined by newlines. `Decision` is `approve` or `deny`.
* `is_token`, `valid_name`, `valid_origin`, `valid_prefix`: what an identifier, a phone's name, an origin and a path prefix may be.
* The bodies: `ChallengeView`, `Respond`, `EnrolFinish`, `Enrolled`.
* `Link::{SignIn, Enrol}` with `to_url()` and a strict `parse()` (exact shape, unique parameters, valid origin, prefix and token; anything else is refused).
