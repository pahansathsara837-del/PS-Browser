import Foundation

enum StartPage {
    static let html: String = """
    <!doctype html>
    <html lang="en">
    <head>
      <meta charset="utf-8" />
      <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
      <title>PS Browser</title>
      <style>
        :root { --bg:#09090f; --panel:rgba(23,23,34,.82); --border:rgba(255,255,255,.1); --text:#f6f5fa; --muted:#a5a3b2; --accent:#f52d63; --accent2:#9556ff; }
        * { box-sizing:border-box; margin:0; padding:0; }
        body { background: radial-gradient(circle at 20% 25%, rgba(245,45,99,.25), transparent 50%), radial-gradient(circle at 82% 70%, rgba(149,86,255,.26), transparent 52%), var(--bg); color:var(--text); font-family:-apple-system,BlinkMacSystemFont,system-ui,sans-serif; min-height:100vh; padding:24px 16px; }
        .wrap { max-width:460px; margin:0 auto; display:flex; flex-direction:column; gap:18px; }
        .clock { text-align:center; font-size:52px; font-weight:300; margin-top:8px; }
        .greet { text-align:center; font-size:12.5px; color:var(--muted); margin-top:-10px; }
        .search { display:flex; gap:8px; padding:6px 8px; border-radius:16px; background:linear-gradient(90deg,rgba(245,45,99,.14),rgba(149,86,255,.16)); border:1px solid rgba(149,86,255,.45); }
        .search input { flex:1; background:none; border:0; outline:0; color:var(--text); font-size:15px; padding:6px; }
        .search button { background:linear-gradient(90deg,var(--accent),var(--accent2)); color:#fff; border:0; border-radius:11px; padding:8px 14px; font-weight:600; }
        .card { background:var(--panel); border:1px solid var(--border); border-radius:18px; padding:14px; }
        .card h3 { font-size:13px; margin-bottom:10px; }
        .grid { display:grid; grid-template-columns:repeat(3,1fr); gap:10px; }
        .tile { display:flex; flex-direction:column; align-items:center; gap:6px; padding:12px 6px; border-radius:14px; background:rgba(255,255,255,.04); border:1px solid var(--border); color:var(--text); text-decoration:none; font-size:11.5px; }
        .ico { width:34px; height:34px; border-radius:10px; display:grid; place-items:center; background:linear-gradient(135deg,var(--accent),var(--accent2)); font-weight:700; color:#fff; }
      </style>
    </head>
    <body>
      <div class="wrap">
        <div class="clock" id="c">10:42</div>
        <div class="greet" id="g">Good evening — PS Browser</div>
        <form class="search" onsubmit="event.preventDefault();var v=document.getElementById('q').value.trim();if(!v)return;location.href=/^https?:\\/\\//i.test(v)?v:(v.includes('.')&&!v.includes(' ')?'https://'+v:'https://www.google.com/search?q='+encodeURIComponent(v));">
          <input id="q" type="search" placeholder="Ask anything or search the web..." autocomplete="off" />
          <button type="submit">Go</button>
        </form>
        <div class="card">
          <h3>Speed Dial</h3>
          <div class="grid">
            <a class="tile" href="https://www.youtube.com"><span class="ico">Y</span><span>YouTube</span></a>
            <a class="tile" href="https://github.com"><span class="ico">G</span><span>GitHub</span></a>
            <a class="tile" href="https://www.google.com"><span class="ico">G</span><span>Google</span></a>
            <a class="tile" href="https://chatgpt.com"><span class="ico">C</span><span>ChatGPT</span></a>
            <a class="tile" href="https://www.figma.com"><span class="ico">F</span><span>Figma</span></a>
            <a class="tile" href="https://www.reddit.com"><span class="ico">R</span><span>Reddit</span></a>
          </div>
        </div>
      </div>
      <script>
        function tick(){var d=new Date();document.getElementById('c').textContent=d.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit',hour12:false});var h=d.getHours();document.getElementById('g').textContent=(h<12?'Good morning':h<18?'Good afternoon':'Good evening')+' — PS Browser';}
        tick();setInterval(tick,15000);
        fetch('https://cdn.jsdelivr.net/gh/pahansathsara837-del/PS-Browser@main/remote/ui-config.json?t='+Math.floor(Date.now()/60000)).then(r=>r.ok?r.json():null).then(u=>{if(!u||!u.theme)return;if(u.theme.accent)document.documentElement.style.setProperty('--accent',u.theme.accent);if(u.theme.accent2)document.documentElement.style.setProperty('--accent2',u.theme.accent2);}).catch(()=>{});
      </script>
    </body>
    </html>
    """
}
