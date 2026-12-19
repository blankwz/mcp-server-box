(async function () {
  await magpie.ready;

  let currentPeriod = "7d";
  try {
    const opts = await magpie.options.get();
    if (opts && (opts.period === "today" || opts.period === "7d" || opts.period === "30d")) {
      currentPeriod = opts.period;
    }
  } catch (_) {}

  const segBtns = Array.from(document.querySelectorAll("#period-seg button"));
  const refreshBtn = document.getElementById("refresh-btn");
  const tipEl = document.getElementById("status-tip");
  const tbody = document.getElementById("models-body");

  function fmtNum(n) {
    const v = Number(n || 0);
    if (v >= 1_000_000) return (v / 1_000_000).toFixed(2) + "M";
    if (v >= 1_000) return (v / 1_000).toFixed(1) + "K";
    return String(v);
  }

  function fmtCost(c) {
    return "$" + Number(c || 0).toFixed(4);
  }

  function syncActive() {
    for (const b of segBtns) {
      b.classList.toggle("active", b.dataset.period === currentPeriod);
    }
  }

  async function load() {
    syncActive();
    tipEl.textContent = "读取中...";
    try {
      const s = await magpie.read("usage:summary", { period: currentPeriod });
      document.getElementById("k-calls").textContent = fmtNum(s.calls);
      document.getElementById("k-errors").textContent = fmtNum(s.errors);
      document.getElementById("k-tokens").textContent = fmtNum(s.tokens);
      document.getElementById("k-cost").textContent = fmtCost(s.cost);

      const models = Array.isArray(s.models) ? s.models : [];
      tbody.innerHTML = "";
      if (models.length === 0) {
        const tr = document.createElement("tr");
        const td = document.createElement("td");
        td.colSpan = 5;
        td.className = "muted";
        td.textContent = "该时间范围内暂无模型调用记录";
        tr.appendChild(td);
        tbody.appendChild(tr);
      } else {
        for (const m of models) {
          const tr = document.createElement("tr");
          const cells = [
            m.model || m.id || "-",
            fmtNum(m.calls),
            fmtNum(m.errors),
            fmtNum(m.tokens),
            fmtCost(m.cost),
          ];
          for (const txt of cells) {
            const td = document.createElement("td");
            td.textContent = txt;
            tr.appendChild(td);
          }
          tbody.appendChild(tr);
        }
      }
      tipEl.textContent = "已更新 " + new Date().toLocaleTimeString();
    } catch (e) {
      tipEl.textContent = "读取失败: " + (e && e.message ? e.message : String(e));
    }
  }

  for (const b of segBtns) {
    b.addEventListener("click", async () => {
      currentPeriod = b.dataset.period || "7d";
      load();
      try {
        await magpie.options.set({ period: currentPeriod });
      } catch (_) {}
    });
  }
  refreshBtn.addEventListener("click", load);
  load();
})();
