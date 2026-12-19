// Scratch only (#3121): the app's own page asks its own commands and says each step to a listener on this machine,
// as the address of a frame, which the page's policy allows. A step is said before it is asked, so a crash names it.
(() => {
  const asks = ASKS;
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  let n = 0;
  const say = (text) => new Promise((ok) => {
    const frame = document.createElement("iframe");
    frame.hidden = true; frame.onload = () => { frame.remove(); ok(); }; setTimeout(ok, 3000);
    frame.src = `http://127.0.0.1:9333/?n=${++n}&t=${encodeURIComponent(text.slice(0, 600))}`;
    document.body.append(frame);
  });
  const call = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args).then((a) => "ok " + JSON.stringify(a), (e) => "refused " + JSON.stringify(e));
  const run = async () => {
    while (!window.__TAURI_INTERNALS__) await sleep(200);
    await say("page up");
    let status = "";
    for (let i = 0; i < 300; i++) {
      status = await call("app_status", {});
      if (status.includes('"state":"ready"') || status.includes('"state":"failed"')) break;
      await sleep(1000);
    }
    await say("status " + status);
    for (const [cmd, args] of asks) {
      await say(`asking ${cmd} ${JSON.stringify(args)}`);
      await say(`answer ${cmd} ${await call(cmd, args)}`);
    }
    await say("done");
  };
  window.addEventListener("load", () => void run());
})();
