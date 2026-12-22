const BRIDGE = "http://127.0.0.1:47653";

const statusEl = document.getElementById("status");
const sendBtn = document.getElementById("send");

async function sendCookies() {
  sendBtn.disabled = true;
  try {
    statusEl.textContent = "正在连接 Cinebox…";
    let info;
    try {
      const res = await fetch(`${BRIDGE}/domain`, { cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      info = await res.json();
    } catch {
      throw new Error("没有连接到 Cinebox。请先在 Cinebox 的刮削器设置里点击「从 Chrome 读取」，再打开本弹窗。");
    }

    statusEl.textContent = `正在读取 ${info.domain} 的 Cookie…`;
    const cookies = await chrome.cookies.getAll({ domain: info.domain });
    const now = Date.now() / 1000;
    const valid = cookies
      .filter((c) => !c.expirationDate || c.expirationDate > now)
      .filter((c) => c.name && c.value !== undefined)
      .sort((a, b) => (b.path || "").length - (a.path || "").length);
    const seen = new Set();
    const parts = [];
    for (const c of valid) {
      if (seen.has(c.name)) continue;
      seen.add(c.name);
      parts.push(`${c.name}=${c.value}`);
    }
    if (parts.length === 0) {
      throw new Error(`Chrome 中没有找到 ${info.domain} 的 Cookie，请先在 Chrome 中打开并登录该网站。`);
    }

    const res = await fetch(`${BRIDGE}/result`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        domain: info.domain,
        cookie: parts.join("; "),
        count: parts.length,
        userAgent: navigator.userAgent,
      }),
    });
    if (!res.ok) throw new Error(`Cinebox 返回 HTTP ${res.status}`);
    statusEl.textContent = `已发送 ${parts.length} 条 ${info.domain} 的 Cookie 到 Cinebox，可以关闭此弹窗。`;
  } catch (e) {
    statusEl.textContent = `失败：${e && e.message ? e.message : String(e)}`;
  } finally {
    sendBtn.disabled = false;
  }
}

sendBtn.addEventListener("click", sendCookies);
sendCookies();