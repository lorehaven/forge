# phone-signin-wire
What a phone and Gatehouse say to each other when a person signs in with the phone instead of a password.

## What it is
The bytes a phone signs (to enrol and to answer a sign-in), the JSON bodies of the calls, the rules for names and identifiers, and the links a QR code carries (`forge-phone://signin?c=<id>&o=<origin>`, `forge-phone://enrol?code=<code>&o=<origin>`). Gatehouse and the phone app both use it, so the message one signs is the message the other checks. No I/O and no cryptography.

## Use cases
- The phone builds `signin_message(...)`, signs it, and sends a `Respond`.
- Gatehouse builds the same bytes and verifies the signature.
- The phone reads the link a QR code (or the system camera) hands it with `Link::parse`.

## Documentation
Full documentation: [Phone sign-in](../../docs/services/gatehouse/phone-signin.md)
