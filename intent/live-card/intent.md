# Watch Claude use the Mac, inside the chat

Status: draft, awaiting Trevor.

## Problem
Claude can use a Mac through Glass, but in the chat Trevor sees only words and the odd screenshot. That isn't enough to hand over a whole Mac.

## What we want
- Claude uses the Mac and the chat shows it live. Watching is the point; the chat itself is how to steer.
- One clear Stop, and a line saying what Claude just did.
- A decision model lets harmless steps run and asks only before what can't be undone, so stepping in is rare.
- Taking over by hand stays, as a backup for when something breaks.

## Limits
- No real Mac's screen or controls on the public internet without Trevor's yes. For now the card works only in Claude Desktop, on a computer with Glass.
- Claude must not be able to approve its own steps.

## Open questions
- Does Claude Desktop hand the card the key that unlocks Take control?
- How should the phone get the real Mac? A connector there has to be public.
