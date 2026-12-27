# Intent: approve what's meant to happen, not a list of clicks

Status: a draft of the simple version, 2026-12-27. Trevor set the direction (there are intents to approve, and key actions to approve, and keep it simple for now). Trevor hasn't approved this draft.

## Problem

Claude plans a list of clicks from what's on the screen, and Glass runs the list. When the person took over in the middle, Glass waited until they were done and then ran the rest, on a screen that was no longer the one it was planned for.

## What we want

- **The request is the yes.** Asking Claude for something approves it. There's no question at the start of a job, nor for ordinary steps.
- **Key actions get one yes each**: sending, buying, deleting for good. The question shows the final version (who, what it says, how much), not only the button. If that changes, the yes is off.
- **Taking over drops the old list.** Claude hears what ran and what didn't, looks again, and plans from there toward what was asked.
- **"Your turn".** Claude can ask the person to do something. They take control, do it and press Done. Claude has to look before it goes on.

## Limits

- "Your turn" and Done only hand over the mouse. Done never counts as a yes, so it does no harm if Claude presses it. There's still no Yes on the card.
- Glass knows that someone used the Mac, not what they did. Bumping the mouse also costs Claude a look.
- The final version is what the app says about its own fields. Where an app says little, the question shows only the button and the window, as before. Text that's not in a field isn't shown.
- Claude decides what to do after it looks. Nothing checks that it still fits the request.
- A connector's tool is known only by its name. One that sends under another name (a calendar event with guests, say) isn't always asked about in Auto.
- In Auto, steps on the screen are Claude Code's own checker's to judge, not Glass's.

## Later, not here

A second model that reasons about whether an action can be undone, or fits the request ("discernment"), and key actions learned from the person's answers.
