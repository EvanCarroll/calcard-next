# TODO

Open items from the December 2026 audit (`2026-12-22_architecture_audit.md`,
section 7). Each comes from reading the code: write a test that fails before
fixing it, and drop the item if it does not reproduce.

## Bugs to fix

1. **An invalid `until` or `frequency` of a JSCalendar rule is ignored by
   expansion.** A bad `until` makes the series unbounded and a bad
   `frequency` falls back to the default; `skip`, `rscale` and
   `firstDayOfWeek` are ignored the same way. An `until` that parses but does
   not convert to a date-time in the zone becomes none without a report.
   Treat them as an invalid `count` is treated (`src/jscalendar/recurrence.rs`,
   `src/jscalendar/expand.rs`).
2. **`DELEGATED-TO` and `DELEGATED-FROM` with several values keep only the
   last on conversion to JSCalendar.** The parser makes one parameter per
   value and each overwrites the one before
   (`src/jscalendar/import/params.rs`). `delegatedTo` and `delegatedFrom` are
   sets.
3. **`contexts`, `mediaType` and `listAs` of a JSContact Directory do not
   come back.** They are written as `TYPE`, `MEDIATYPE` and `INDEX`, which
   the conversion to JSContact does not read on `ORG-DIRECTORY` (`TYPE`,
   `MEDIATYPE`) and `SOURCE` (`TYPE`, `INDEX`). See the table in
   `src/jscontact/import/convert/named.rs`; RFC 9555, Section 2.10.4.
4. **A `JSCOMPS` is written for a name or address that is not
   `isOrdered: true`**, so an unordered Card comes back ordered
   (`src/jscontact/export/convert/components.rs`). Changes golden lines.
5. **Valid recurrence rules are rejected** (`src/datecalc/validate.rs`):
   `BYSECOND=60`, which RFC 5545 allows, and a `BYSETPOS` beyond a limit that
   depends on the frequency (31 for `MONTHLY`, 53 for `WEEKLY`), where
   RFC 5545 allows 1 to 366 for every frequency.
6. **`estimatedDuration` of an Event is written as `ESTIMATED-DURATION` on a
   VEVENT**, which the conversion back reads only on a VTODO
   (`src/jscalendar/export/properties.rs`). Keep it as `JSPROP` on an Event.

## To make more liberal

These follow from the robustness rule in `AGENTS.md`.

- **A `BYDAY` ordinal in a rule that is not `MONTHLY` or `YEARLY`**
  (`FREQ=WEEKLY;BYDAY=2TU`) is an error, and only `DTSTART` is returned.
  Ignore the ordinal and expand as `BYDAY=TU`, as python-dateutil does; the
  problem can still be reported next to the instances.
- **An `RRULE` with a `BY*` part that is out of range** (`BYHOUR=300`) is
  kept as text as a whole, so the event no longer recurs. Without `strict`,
  drop the part and keep the rule. `COUNT` and `INTERVAL` have no safe
  reading and stay as they are.

## Decisions for the owner

- **`LABEL` or `X-ABLabel` for the `label` of a resource.** RFC 9555,
  Section 2.11.11 maps it to a grouped `X-ABLabel` and defines `LABEL` only
  for `ADR`. The library writes a `LABEL` parameter for every resource, and
  `X-ABLabel` only where the label came from one. Following the RFC changes
  the vCard of every resource with a label.

## Shelved

- With several titles in one group, `titles_of_organizations` keeps the last.
- The tokenizer keeps three quirks: interior white space is collapsed only
  when the token is buffered, quotes in the middle of a borrowed token are
  kept, and a trailing backslash before CR is kept in a borrowed token.

## Not planned

Stricter than the input needs, or not expected from real producers:

- Rejecting `BYSETPOS` without another `BYxxx` part, `BYDAY=0MO`, and `by*`
  values that are out of range on conversion to iCalendar.
- Values after the last known position of `N` (7) or `ADR` (18), two
  `JSCOMPS` parameters on one property, malformed `JSCOMPS` entries, empty
  objects and arrays dropped without a `JSPROP`, an `INTEGER` beyond 32 bits.
- An `ATTENDEE` with the address of the organizer and only `ROLE=OWNER` is
  folded into `ORGANIZER`; a comment in
  `src/jscalendar/export/participants.rs` says this is intended.
