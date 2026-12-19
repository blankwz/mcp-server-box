(async function () {
  await magpie.ready;

  const listEl = document.getElementById("list");
  const searchEl = document.getElementById("search-input");
  const labelEl = document.getElementById("new-label");
  const textEl = document.getElementById("new-text");
  const addBtn = document.getElementById("add-btn");
  const toastEl = document.getElementById("toast");

  let items = [];
  try {
    const opts = await magpie.options.get();
    if (opts && Array.isArray(opts.items)) {
      items = opts.items;
    }
  } catch (_) {}

  function notify(msg) {
    toastEl.textContent = msg;
    window.setTimeout(() => {
      if (toastEl.textContent === msg) toastEl.textContent = "";
    }, 2200);
  }

  async function persist() {
    try {
      await magpie.options.set({ items });
    } catch (e) {
      notify("保存失败（请等待 1 秒后重试）: " + (e && e.message ? e.message : ""));
    }
  }

  function copyText(txt) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(txt).then(
        () => notify("已复制到剪贴板"),
        () => fallbackCopy(txt)
      );
    } else {
      fallbackCopy(txt);
    }
  }

  function fallbackCopy(txt) {
    const ta = document.createElement("textarea");
    ta.value = txt;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    try {
      document.execCommand("copy");
      notify("已复制到剪贴板");
    } catch (_) {
      notify("复制失败，请手动选中复制");
    }
    document.body.removeChild(ta);
  }

  function render() {
    const q = (searchEl.value || "").trim().toLowerCase();
    const filtered = items.filter(
      (it) =>
        !q ||
        (it.text || "").toLowerCase().includes(q) ||
        (it.label || "").toLowerCase().includes(q)
    );
    listEl.innerHTML = "";
    if (filtered.length === 0) {
      const div = document.createElement("div");
      div.className = "empty";
      div.textContent = "暂无匹配的短语";
      listEl.appendChild(div);
      return;
    }
    for (const it of filtered) {
      const row = document.createElement("div");
      row.className = "item";

      const main = document.createElement("div");
      main.className = "item-main";
      if (it.label) {
        const b = document.createElement("span");
        b.className = "badge";
        b.textContent = it.label;
        main.appendChild(b);
      }
      const txt = document.createElement("div");
      txt.className = "item-text";
      txt.textContent = it.text || "";
      main.appendChild(txt);

      const acts = document.createElement("div");
      acts.className = "actions";
      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.textContent = "复制";
      copyBtn.addEventListener("click", () => copyText(it.text || ""));

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "danger";
      delBtn.textContent = "删除";
      delBtn.addEventListener("click", async () => {
        items = items.filter((x) => x.id !== it.id);
        render();
        await persist();
      });

      acts.appendChild(copyBtn);
      acts.appendChild(delBtn);
      row.appendChild(main);
      row.appendChild(acts);
      listEl.appendChild(row);
    }
  }

  addBtn.addEventListener("click", async () => {
    const text = (textEl.value || "").trim();
    if (!text) return;
    const label = (labelEl.value || "").trim();
    items = [{ id: "p_" + Date.now(), label, text }, ...items];
    labelEl.value = "";
    textEl.value = "";
    render();
    await persist();
    notify("已添加并保存");
  });

  searchEl.addEventListener("input", render);
  render();
})();
