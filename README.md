<p align="center"><img src="assets/spark.svg" width="88" alt=""></p>
<h1 align="center">Inventory App</h1>
<p align="center">Counts what a small shop has, and sells it.<br>Runs on your PC. Works without internet.</p>

## What it does

- **Stock.** Search, filter by in stock, low, out or new, and change counts in place.
- **Barcodes.** Scan with a USB scanner or your phone. Name, brand and category are filled in from open product databases when the PC is online.
- **Selling and receipts.** Every receipt gets its own number, such as `K7-00042`. Prints on ESC/POS receipt printers. Labels print on ESC/POS or ZPL printers.
- **Several tills.** Optional. Run the small sync server on any PC or server and connect each till to it.
- **Follows Windows.** Uses your accent colour and light or dark mode, and changes when you do.

## Install

Download `inventory-app-windows` from the latest [CI run](../../actions/workflows/ci.yml) and run the installer. It needs no administrator rights. It is not code-signed, so Windows may say "Unknown publisher": choose **More info**, then **Run anyway**.

Data is kept in `%LOCALAPPDATA%\io.github.mariusbrugmann.inventoryapp`. Settings, Backup makes a copy you can restore.

## Run a sync server

```
inv-sync-server --db store.db --listen 0.0.0.0:4780
```

It prints an access token the first time. In the app, enter `http://<that PC>:4780` and the token.

On a shop network, plain `http` is accepted for private addresses. To reach the server over the internet, put it behind a reverse proxy with HTTPS; the app refuses plain `http` to a public address.

## Phone as scanner

Choose **Phone** in the app and scan the code it shows. The phone must be on the same network. It warns about the certificate the first time, because your PC made that certificate itself; phones only allow the camera on a secure page. Windows Firewall may ask to allow the app on private networks.

## Before you sell with it

This has not been approved or declared as a cash register system anywhere. Denmark, Norway and Sweden each have legal requirements for tills. Check what applies to your shop before relying on it for sales.

## Build

```
cd ui && npm ci && npm run build && cd ..
cargo test
cd apps/desktop && npx @tauri-apps/cli@2 build     # Windows installer
```

To work on the UI in a browser against the real backend:

```
cargo run -p inv-devhost        # http://127.0.0.1:4790
```

How it fits together: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Why it looks this way: [docs/DESIGN.md](docs/DESIGN.md). Instrument Sans is used under the [Open Font License](ui/public/fonts/OFL.txt).
