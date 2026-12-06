// FileClean website: latest-release download links, the typing prompt,
// reveal-on-scroll and the endless screen strips.
(() => {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;

  // Point every download button at the newest release's Windows zip.
  // The links already work without this; it only keeps them current.
  fetch("https://api.github.com/repos/Gacaca6/fileclean/releases/latest")
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((rel) => {
      const zip = (rel.assets || []).find((a) => /windows-x64\.zip$/.test(a.name));
      if (!zip) return;
      document.querySelectorAll("[data-download]").forEach((a) => (a.href = zip.browser_download_url));
      document.querySelectorAll("[data-version]").forEach((el) => (el.textContent = rel.tag_name));
      const mb = (zip.size / 1048576).toFixed(1) + " MB";
      document.querySelectorAll("[data-size]").forEach((el) => (el.textContent = mb));
    })
    .catch(() => {});

  // Typing prompt in the hero.
  const typed = document.getElementById("typed");
  const lines = [
    "Find installers for apps I already have",
    "Clear node_modules from old projects",
    "Sweep screenshots older than two weeks",
    "Keep my photos, lose the clutter",
  ];
  if (typed && !reduced) {
    let li = 0, ci = lines[0].length, deleting = true;
    const tick = () => {
      const line = lines[li];
      if (deleting) {
        ci--;
        if (ci <= 0) { deleting = false; li = (li + 1) % lines.length; }
      } else {
        ci++;
        if (ci >= lines[li].length) { deleting = true; typed.textContent = lines[li]; return setTimeout(tick, 2200); }
      }
      typed.textContent = (deleting ? line : lines[li]).slice(0, Math.max(ci, 0));
      setTimeout(tick, deleting ? 28 : 55);
    };
    setTimeout(tick, 2600);
  }

  // Reveal on scroll (also draws the hand-drawn arrows).
  const items = document.querySelectorAll(".reveal");
  if ("IntersectionObserver" in window && !reduced) {
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => {
        if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); }
      });
    }, { threshold: 0.18, rootMargin: "0px 0px -40px 0px" });
    items.forEach((el) => io.observe(el));
  } else {
    items.forEach((el) => el.classList.add("in"));
  }

  // Endless strips: duplicate each track once so the loop is seamless.
  document.querySelectorAll(".track").forEach((t) => {
    [...t.children].forEach((c) => {
      const copy = c.cloneNode(true);
      copy.setAttribute("aria-hidden", "true");
      copy.querySelector("img").alt = "";
      t.appendChild(copy);
    });
  });
})();
