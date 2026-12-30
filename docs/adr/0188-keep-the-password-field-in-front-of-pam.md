# 0188. Keep the password field in front of PAM

Status: accepted

## Context

The lock screen, login screen and polkit dialog showed the state of the PAM
conversation: no field until PAM asked, a **Try again** button after a failure or a
timeout, and responses ignored during the delay between attempts. A lock screen that
slept longer than `auth-timeout` greeted its owner with an authentication failure,
although nobody had tried to unlock it.

## Decision

The password field belongs to the person, and PAM attempts are a detail behind it.

- The field is shown from the start, labelled with PAM's usual first question. What is
  typed or submitted before PAM asks answers its first secret question. A visible
  question (`echo`) or a later one starts with an empty field.
- An attempt that ends while it waits for the person says nothing. The next key starts
  another. Only a submitted response, or a module that refuses at once, can show an
  error.
- After a failure the next attempt starts by itself, no sooner than two seconds after
  the previous one, and the field stays open meanwhile.

The guarantees of an attempt do not change: one generation per attempt, bounded life,
and only an authenticated result with a passed account check unlocks, starts a session
or authorizes.

## Consequences

- There is no **Try again** or **Retry** action to press.
- A PAM stack whose first question is not the password still gets the first secret
  response typed. This was already the case after a failure.
- An attempt can be running that nobody asked for. It costs one waiting worker, bounded
  by `auth-timeout`, and lets a fingerprint reader or security key work without typing.
