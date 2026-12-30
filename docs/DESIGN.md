# Design direction

- **Product.** Counts what a small shop has, and sells it.
- **Character.** Brisk, plain-spoken, tactile.
- **World.** The shelf edge and the till: printed price labels, thermal paper.
- **Moments.** Two objects are drawn as real things. The *shelf label* of the selected item
  (name, price, bars), exactly as it prints. The *receipt*, as paper. Everything else is quiet.
- **Signature.** The four-point spark, in the user's Windows accent. It marks the app and the
  current selection. Nowhere else, and never on a tile, in a box, or with a shadow.

**From AI Rewriter:** Instrument Sans; the spark geometry; the palette rule (surfaces take
about 6% of the accent, and accent fills are lightened or darkened until text on them reaches 4.5:1).

**Type.** Instrument Sans only. 13 / 14 / 16 / 20 / 28. Weights 400, 500, 600. Figures tabular.

**Colour.** Neutral ramp from the palette rule. One accent: primary action, selection, focus.
Low and out of stock get amber and red text plus words, never colour alone.

**Layout.** A desktop tool, not a web page. No marketing cards, no stat tiles.

```
+----------------------------------------------------------------+
| *  Stock  Sell  Receipts            Phone   Synced   Settings   |
+-----------------------------------------+----------------------+
| [search or scan               ]  + Add  |   .--------------.   |
| All 214  In 180  Low 22  Out 12  New 9  |   | Havregryn    |   |
|-----------------------------------------|   | 18,95 kr     |   |
| Havregryn 1 kg     18,95     -   24  +  |   | ||||| || ||| |   |
|*Kaffe, mork 500 g  64,00     -    3  +  |   '--------------'   |
|                              Low        |   fields, history    |
+-----------------------------------------+----------------------+
```

**Motion.** Only as an answer to an action. 120-180 ms. Counts change in place.

**Copy.** Sentence case, plain verbs, no exclamation marks. A button and its result share a word.
