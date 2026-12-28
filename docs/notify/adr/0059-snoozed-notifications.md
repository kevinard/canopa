# Snoozed notifications

Status: accepted (2026-12-28). Amends ADR 0049 and ADR 0052.

## Context

A notification that matters later could only stay in the Center among the others or
be dismissed. Some applications offer their own Snooze action, but most do not, and
it stops working once the sender is gone.

## Decision

A **Snoozed Notification** is a retained thread with a wake time,
`snoozed_until`, stored beside its status rather than as another status. Snoozing is
the user's choice about presentation: the sender lifecycle goes on, and the sender
receives no signal.

- Any retained notification that is active or still requires attention can be
  snoozed, up to 100 at a time. Transient notifications cannot, because their
  content is never stored.
- While snoozed it has no banner or timeout, and it is left out of the Center list,
  the counts, the lock screen, bulk commands and retention. The Center shows one line
  for all of them, which opens to list each with its time and a **Wake** button.
- A replacement updates it silently. Dismissal, sender withdrawal and acknowledgement
  end the snooze for good.
- Waking, on time or by the user, makes the thread active and gives it one banner
  opportunity under the policy of that moment. Do Not Disturb leaves it quiet in the
  Center. A drop rule silences it instead of discarding it, because the user asked for
  it to return.
- If the sender lifecycle had ended (the notification expired, or Notify restarted),
  it returns without the sender's actions, and closing it later publishes nothing.

The clock is one task on an absolute `CLOCK_REALTIME` timer for the earliest wake
time. Tokio's timers stop during suspend and do not see clock changes, so
**Tomorrow** would come late on a laptop.

The choices are 30 minutes, 3 hours and tomorrow at 09:00, chosen from a clock button
beside the card's close control. The panel protocol gained an action `detail` and a
control `symbol` for the menu and the line; both are optional and generic.

## Consequences

- Schema version 4. An older Notify refuses the database, as with every migration.
- A notification snoozed across a restart shows no **Join** or **Reply** when it
  returns, even if its application is still running.
- The number and length of the choices are fixed; there is no custom time.
