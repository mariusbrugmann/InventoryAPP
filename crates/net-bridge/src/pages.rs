//! The two pages the bridge writes itself. Self-contained: no external files.

macro_rules! page {
    ($body:literal) => {
        concat!(
            "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">",
            "<title>Phone scanner</title><style>",
            ":root{color-scheme:dark}*{box-sizing:border-box}",
            "body{font:17px/24px system-ui,sans-serif;max-width:22rem;margin:3rem auto;padding:0 16px;background:#121216;color:#ececf2}",
            "h1{font-size:20px;font-weight:600}",
            "input,button{font:inherit;width:100%;height:52px;margin-top:12px;border-radius:10px}",
            "input{font-size:24px;text-align:center;letter-spacing:.2em;border:1px solid #6c6c78;background:#26262c;color:inherit}",
            "button{border:0;background:#ececf2;color:#121216;font-weight:600}",
            ":focus-visible{outline:2px solid #ececf2;outline-offset:2px}",
            "#m{color:#ff8a8a}",
            "</style></head><body>",
            $body,
            "</body></html>"
        )
    };
}

pub const GONE: &str = page!("<h1>Not connected</h1><p>Scan the code on the computer again.</p>");

const CODE_FORM: &str = page!(
    "<h1>Connect phone</h1><form id=\"f\"><label for=\"c\">Type the 6-digit code shown on the computer.</label>\
<input id=\"c\" inputmode=\"numeric\" autocomplete=\"one-time-code\" maxlength=\"7\" required>\
<button>Connect</button><p id=\"m\" role=\"alert\"></p></form>\
<script nonce=\"NONCE\">\
const say=t=>document.getElementById('m').textContent=t;\
document.getElementById('f').addEventListener('submit',async e=>{e.preventDefault();say('');\
try{const r=await fetch('/pair',{method:'POST',headers:{'Content-Type':'application/json'},\
body:JSON.stringify({code:document.getElementById('c').value})});\
if(r.ok){location.replace('/p/'+(await r.json()).token+'/')}\
else{say(r.status===401?'That code is not right. Check the computer.':'Start phone scanning again on the computer.')}}\
catch{say('No answer. Check the phone is on the same Wi-Fi.')}});\
</script>"
);

pub fn code_form(nonce: &str) -> String {
    CODE_FORM.replace("NONCE", nonce)
}
