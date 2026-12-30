# Design audit

Audited 29 December 2026 at commit `c83a25b`. Three audits in one list: `unslop`, `make-interfaces-feel-better` (below: "feel-better", full mode) and `frontend-design`.

## Outcome

Written before the fixes. Since then every high, medium and low item is fixed, with two exceptions:
M7 is kept on purpose (continental separators for every currency), and M5's wording has not been
checked on real phones. `ui/dev/edges.mjs` checks most of the fixes.

## Verdict

**Block until the high items are fixed.** The look is right and needs no redesign. The shelf label and the receipt carry the character, everything around them is quiet, and unslop finds no slop signs. Text contrast holds in all six theme and accent combinations measured.

What fails is behaviour at the edges. Changing a currency's decimals rewrites every price. A failed save can show nothing at all. Edits in Settings vanish. The keyboard cannot get from the list to the item it just opened.

5 high, 11 medium, 9 low.

## Fix list

### High

**H1. Changing the currency's decimals multiplies every price by 100**
- Where: `ui/src/views/Settings.tsx:70-89`, `ui/src/components/CurrencyFields.tsx:57-62`, `crates/storage/src/settings.rs:180`
- What a person sees: Settings, Shop, Other, ISK, Decimals 0, Save. The app says "Saved". The mug that cost 49,50 now costs 4.950.
- Fix: convert `price_minor` in the same transaction as the setting: multiply by `10^(new - old)`, rounding half up when decimals drop. Before saving, when there are items and the decimals change, use `ask()`. Title "Change to 0 decimals?", body "Prices are rounded to whole amounts. 49,50 becomes 50.", button "Change currency". If conversion is not wanted, lock Decimals once there are items.
- From: walkthrough (functional)
- Evidence: real backend. Prices `49,50 kr`, `89,00 kr`, `1.234.567,89 kr` became `kr4.950`, `kr8.900`, `kr123.456.789`. No question was asked.

**H2. Save does nothing visible when the problem is above the scroll**
- Where: `ui/src/views/AddItem.tsx:104-107` and `:119-122`, `ui/src/views/ItemPane.tsx:44-47` and `:58-61`
- What a person sees: they fill in "How many you have" at the bottom and press Save item. Nothing happens. The messages are hidden behind the shelf label. A duplicate barcode does the same.
- Fix: after `setErrors`, move focus to the first field at fault: `form.querySelector('[aria-invalid="true"]')?.focus()` in a layout effect that runs when `errors` changes because of a save. Add `scroll-padding-top: 32px` to `.pane-scroll`, so the label above the field shows too.
- From: feel-better (feedback), frontend-design (failure gives direction)
- Evidence: at 900x600 the errors sat at y=99 and y=199. The visible form starts at y=250. Focus stayed on Save item. Also seen at 1280x800 with a duplicate barcode.

**H3. Unsaved edits in Settings are dropped without a word**
- Where: `ui/src/views/Settings.tsx:43` (`key={open}` remounts), `:62-68` Shop, `:123-134` Receipt, `:235-240` and `:296-302` Printers
- What a person sees: they add a logo and an address to the receipt, look at Stock, come back, and it is gone. Stock asks "Save changes?" in the same situation, so they expect it here.
- Fix: keep the drafts outside the component, as `AddItem` and `ItemPane` already do (`kept`, `drafts`), and clear them on Save or Discard. No dialog is needed.
- From: feel-better (follow the action through every state)
- Evidence: real backend. Logo and "Nørregade 41" entered, then Stock, then Settings: the field was empty and no dialog had appeared. The same for the shop name when switching section.

**H4. The keyboard cannot reach the item it opened**
- Where: `ui/src/views/Stock.tsx:99-104` and `:252`, `ui/src/components/Stepper.tsx:23-52`
- What a person sees: arrow to an item, Enter, the pane opens, but focus stays in search. Tab goes through three controls in every row, and the list keeps drawing new rows ahead of it.
- Fix: when Enter opens an item, focus the count field in the pane, so "fix a count" is arrow, Enter, type, Enter. A mouse click keeps focus in search as now. Give `Stepper` a `tabbable` prop and set `tabIndex={-1}` on row steppers. The + and - keys already work on the current row.
- From: feel-better (interactions)
- Evidence: 214 items, one opened with Enter. After 700 presses of Tab, focus was still in the list.

**H5. The price field in Sell hides digits**
- Where: `ui/src/styles/views.css:541` (84px column), `:936` (76px), `:565-569`
- What a person sees: an item at 1.234.567,89 reads "1.234.567" in the price field. It looks like a complete, different price.
- Fix: price column 112px at `:541` and 104px at `:936`, and `.price-input { padding: 0 var(--s1) }` below 960px. The name gets narrower, which M2 covers.
- From: feel-better (test the content that breaks the example)
- Evidence: inner width 66px. `12.345,67` fits. `123.456,78` needs 74 and `1.234.567,89` needs 86.

### Medium

**M1. Focus is lost after the main actions, and typing then goes nowhere**
- Where: `ui/src/views/AddItem.tsx:117`, `ui/src/views/Sell.tsx:253-255`, `ui/src/views/Receipts.tsx:206-212`, `ui/src/views/ItemPane.tsx:49-57` and `:129`, `ui/src/views/Stock.tsx:212`, `ui/src/state/sale.ts:46`
- What a person sees: they issue a receipt with the mouse, the screen says "Ready for the next sale", they type a name, and nothing appears.
- Fix: after Issue receipt and after removing a sale line, focus the Sell search box. After Save item, focus the pane's count field. After Save changes or Discard by mouse, focus the Name field. After closing the pane with the X, focus Stock search, as Esc already does. After Void, focus the pane's close button.
- From: feel-better (keep focus when contents change)
- Evidence: `document.activeElement` was `<body>` after Save item, after Save changes by mouse, after Discard on leaving, after Issue receipt, after Void and after Remove. "Kaffe" typed after issuing left the search box empty.

**M2. Two items with long names look identical**
- Where: `ui/src/views/Stock.tsx:235`, `ui/src/views/Sell.tsx:185-188` and `:208`, `ui/src/styles/views.css:260-269`
- What a person sees: at 900px, "Økologisk kaffe hele bø…" twice in the sale. One is 1000 g, the other 2000 g. Nothing on the row tells them apart.
- Fix: in `.sale-row`, let the whole name wrap: `.sale-row .name { white-space: normal; overflow-wrap: anywhere }`. A sale has few rows and `min-height` already lets them grow. The names differ at the end, so a two-line limit is not enough here. In the stock row, whose height is fixed, allow two lines (`-webkit-line-clamp: 2`) when there is no brand or unit line; that shows about 65 of 80 characters at 900px and all of them at 1280. Add `title={item.name}` in all three places.
- From: feel-better (typography)
- Evidence: 80-character names at 900x600 left the sale name 164px. At 1280 the end was cut as well: "stor pose 10…".

**M3. Ctrl+Enter does nothing in the quantity field**
- Where: `ui/src/components/Stepper.tsx:39-43`
- What a person sees: they type a quantity and press Ctrl+Enter, the shortcut shown on Issue receipt. Nothing is issued. This is where focus is most likely to be.
- Fix: in the Enter branch, commit the typed number, then return without `stopPropagation` when `e.ctrlKey` is set, so the shortcut sees the new quantity.
- From: walkthrough (functional)
- Evidence: 3 typed in the quantity, then Ctrl+Enter: no receipt. The same keys from Payment issued it.

**M4. Setup drops the printer without saying so**
- Where: `ui/src/views/Setup.tsx:71-72`
- What a person sees: they turn on "I have a receipt printer", do not choose one, and press Open the shop. The first sale then says "Set up printer".
- Fix: in `next()`, when `printerOpen` and `readConnection(printer)` returns `missing`, stop and show it in the footer: "Choose a printer first, or turn this off". Keep the button enabled.
- From: feel-better (feedback)
- Evidence: after Open the shop, `receipt_printer` was `null` and no message had been shown.

**M5. The phone warning gives steps the phone does not show**
- Where: `ui/src/components/Pairing.tsx:64`
- What a person sees: the hardest step of pairing. The text says "Choose Advanced, then Continue". An iPhone shows "Show Details", then "visit this website". Chrome on Android shows "Advanced", then "Proceed to …".
- Fix: "The first time, the phone warns that the connection is not private. That is this PC answering. On iPhone: Show Details, then visit this website. On Android: Advanced, then Proceed."
- From: unslop (copy), frontend-design (writing)
- Evidence: text read in the app. The browser wording is from knowledge of Safari and Chrome, not from a phone. Check it on one of each.

**M6. The window can open taller than the screen, with Issue receipt below the edge**
- Where: `apps/desktop/src/main.rs:98-99`
- What a person sees: on a 1366x768 laptop the window opens at 800. At 125% scaling the screen has about 614 units of height before the taskbar, less than the minimum of 600 plus title bar and taskbar.
- Fix: `min_inner_size(900.0, 480.0)`. Before building, compare 1280x800 with the monitor's work area and call `.maximized(true)` when it does not fit.
- From: feel-better (narrow viewport)
- Evidence: read from code and arithmetic. **Not verified on Windows.** The layout itself holds at 900x520: total and Issue receipt stay in view.

**M7. Every currency uses the Danish separators**
- Where: `ui/src/lib/money.ts:13-18`, `crates/core/src/money.rs:29-46`
- What a person sees: a shop that chooses Other and USD gets `$24,95` on shelf labels and receipts.
- Fix: add a "Decimal mark" choice (comma, point) beside Decimals in `CurrencyFields`, stored on `Currency` and used by both formatters. Comma for the four presets, point for Other. The thousands separator is the other one.
- From: unslop (one number format), frontend-design (writing)
- Evidence: USD in the fixture: list `$15,00`, label `$24,95`.

**M8. The receipt on screen breaks lines the printer does not**
- Where: `ui/src/styles/objects.css:106-115`, `ui/src/components/ReceiptPaper.tsx:4`
- What a person sees: a long name with one word stranded on its own line: "… bønner fra / Guatemala / mørkristet uden …". It looks like a printing fault. The paper is the app's main promise of accuracy.
- Fix: the backend already wraps to 48 columns, about 285px at 13px. Give the paper that room: `.paper-edge { max-width: 312px }` and `.paper { padding-inline: 12px }`, which leaves 288px. The 58 mm paper already fits.
- From: frontend-design (the memorable thing), feel-better (typography)
- Evidence: real backend, 80-character name, content width 264px.

**M9. A 7-digit price runs into the status word**
- Where: `ui/src/styles/views.css:223`
- What a person sees: "1.234.567,89 kr Low", with the price out of line with the column above it.
- Fix: price column `96px` becomes `112px`. Keep it fixed, so rows still line up. In `.receipt-row` (`:955`) the 96px column becomes 112px too.
- From: unslop (numbers align right in one column)
- Evidence: the text ends at x=1089.9 in a column that ends at 1084. The gap to "Low" is 6px instead of 12.

**M10. The app blames a token that was never sent**
- Where: `crates/sync/src/client.rs:37-39`, `ui/src/views/Settings.tsx:469`, `ui/src/views/Setup.tsx:54`
- What a person sees: they leave Access token empty and press Test connection: "The server did not accept the token." No server was contacted, and the address may be wrong as well.
- Fix: when the token is empty, "Type the access token" on the token field, checked beside the address check in both views. Call it "access token" in the backend messages, as the field does.
- From: unslop (copy)
- Evidence: real backend, address `http://127.0.0.1:9`. An empty token gives the token message. With any token the answer is "The server cannot be reached".

**M11. Issue receipt jumps when it fails**
- Where: `ui/src/views/Sell.tsx:291-294`, `ui/src/views/Sell.tsx:213` with `ui/src/styles/views.css:554-556`
- What a person sees: the button moves up as the error appears under it, away from the pointer that is about to try again. At 900px a row also grows when "None in stock. You can still sell it." appears.
- Fix: put `<Outcome>` above the button, so the total moves and the button stays. Shorten the stock warning to "None in stock, can still be sold" and "Only 5 in stock", which fit one line at 1280, and set `min-height: 72px` on `.sale-row` below 960px.
- From: feel-better (keep the target still)
- Evidence: the button went from y=736 to y=700. The row went from 57 to 77px.

### Low

| | Where | What a person sees | Fix | From | Evidence |
| --- | --- | --- | --- | --- | --- |
| L1 | `ui/src/views/Setup.tsx:286-296` | The receipt in setup is not the one they get: large centred name and "Prices include 25% VAT". The real one has a small bold name and "VAT 25%" with an amount. | Name `large: false`, no space block under it, and a row `VAT 25%` with `17,59` | frontend-design | Setup and first real receipt side by side |
| L2 | `ui/src/styles/objects.css:4-10` | The close X sits across the rail's grey lip. | `.pane .rail { padding-top: 36px }`, and `top: 33px` on its `::before` | feel-better (surfaces) | Seen at 1280 and 900 |
| L3 | `ui/src/styles/base.css:175-178` | A pressed primary button looks the same as a hovered one. | `:active { background: color-mix(in srgb, var(--accent-hover) 88%, var(--text)) }`, then check the label still reaches 4.5:1 | feel-better (interactions) | One rule covers both states |
| L4 | `ui/src/app.tsx:107-125` | Tab leaves the phone panel while it stays open over the page. | Close it on `focusout` when the new target is outside the panel and its button | feel-better | Second Tab lands on Settings, panel still open |
| L5 | `crates/receipts/src/transport.rs:46`, `transport/windows.rs:27` | "(Connection refused (os error 111))" at the end of a clear message. | Drop `({cause})` from the message and log it | unslop (copy) | Test print to 192.0.2.1 |
| L6 | `ui/src/components/ItemFields.tsx:40` | "Your own item number" already holds `LXTXZP`, which the app made up. | Label "Item number", placeholder "Made for you if empty" | unslop (copy) | First saved item |
| L7 | `ui/src/views/Settings.tsx:482`, `Setup.tsx:177` | "Shown on the server when it was installed." The server is not installed; it prints the token each time it starts. | "The server prints it when it starts." | unslop (copy) | `crates/sync-server/src/main.rs`, `run` |
| L8 | `ui/src/views/Receipts.tsx:220`, `ItemPane.tsx:195` | A sale note stands alone above the paper as "paid by Lone". "1 copies". | "Note: paid by Lone". "copy" when the field is 1 | unslop (copy) | Both on screen |
| L9 | `crates/net-bridge/src/pages.rs:8-13` | Typing the address by hand opens a white browser-default page; scanning opens the dark one. | Use the colours, 52px controls and 10px radius from `ui/phone/scan.css` | frontend-design | Both pages at 360x640 |

## Functional bugs

H1, H3, M3, M4 and M10 above. Also:

- **Fast Tab through a count jumps back.** `ui/src/components/Stepper.tsx:32-34` calls `select()` one frame after focus, and in Chromium that takes focus back if it has moved on. Reproduced with Tab pressed without pauses, not at 120 ms. Fix: inside the frame, `if (document.activeElement === el) el.select()`.
- **After a failed automatic print, the button says "Print again"** though nothing was printed (`ui/src/views/Sell.tsx:330`). Say "Print" until one has succeeded.

## Checked and fine

- **Tasks.** Setup by keyboard needs one name and five presses of Enter, far under two minutes. An unknown barcode, a duplicate barcode, fixing a count, finding low stock, two sales, voiding, a logo, a printer that does not exist, pairing, and backup then restore all complete.
- **Double clicks.** Save item, Save and add another, and Issue receipt made exactly one item or receipt each, with answers at 0 ms and at 300 ms.
- **Contrast**, computed from the page on 13 screens, light and dark, with #0078d4, #ffb900 and #767676. All enabled text is at least 4.5:1, with one exception: secondary text on the row under the arrow keys, dark yellow, at 4.42. Not worth a change. The disabled minus is 1.7 to 1.9, and disabled controls are exempt.
- **Layout shift.** A count going from 24 to 99.999, and "Low" appearing, moved nothing in the row. "Low" follows the count by about 0.3 s.
- **Focus.** 30 presses of Tab on each of the four screens: every stop had a visible ring. Dialogs keep focus inside, start on Cancel, and return it when cancelled. Esc closes the phone panel and returns to its button.
- **Reduced motion** sets all durations to 0. **Forced colours** stays usable.
- **900x600 at 150%**: nothing runs off the window. A 60-character shop name is cut cleanly.
- **Empty and error states** say what happened and what to do. A failed stock change puts the number back and says so on the row.
- **The sale note** is labelled "Note for yourself, not printed", and that is true.
- **unslop signs**: none. No glows, gradients on surfaces, uppercase labels, emoji, pills or stat cards. One icon set, one stroke. The spark appears only as the mark and the selection.

| feel-better category | Result |
| --- | --- |
| Interactions | H4, M1, M3, L3, L4 |
| Feedback | H2, H3, M4, M11 |
| Animations | Clear (CSS read, reduced motion checked, not slowed to 10%) |
| Surfaces | L2 |
| Typography | H5, M2, M8, M9 |
| Icons | Clear |
| Performance | No `transition: all`. No trace recorded |

## Considered and rejected

| Candidate | Reason |
| --- | --- |
| Bold on the chosen tab moves its neighbours | Measured at 0.4 to 2 px. Not noticeable |
| Primary button looks disabled with a grey accent | It is the person's Windows accent, and the disabled button has no fill |
| Surfaces read as blue or brown | About 6% accent is the agreed direction |
| Scale buttons down when pressed | A till is used all day. A colour change is enough (L3) |
| Empty right half in Settings on a wide window | Forms are capped at 480px so they can be read. Filling it would be decoration |
| Save receipt printer works although the test failed | A printer that is switched off can still be set up |
| A 9-digit count is cut in its field | No small shop counts that |
| Reserve space for error text under every field | Forms would be half empty in the normal case. H2 solves the real problem |

## Not verified

- Anything on Windows itself: the native window, WebView2, a live accent change, file dialogs, real printers.
- The phone camera. No camera started in the test browser, so only its fallback, the lost contact message and the typed-code page were seen.
- Online barcode lookup against the real services, which are blocked here. "Found" was seen with fixture data only.
- The backend binary used for the walkthrough was built before `c83a25b` and printed "TOTAL". The current source says "Total", so that is not listed.
