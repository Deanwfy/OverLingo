(function () {
    var root = document.documentElement;
    var STORAGE_KEY = "overlingo-lang";
    var reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    var animated = !reduceMotion && "IntersectionObserver" in window;

    function currentLang() {
        var fromUrl = new URLSearchParams(location.search).get("lang");
        if (fromUrl === "en" || fromUrl === "zh") return fromUrl;
        try {
            var saved = localStorage.getItem(STORAGE_KEY);
            if (saved === "en" || saved === "zh") return saved;
        } catch (_) {}
        var languages = navigator.languages || [navigator.language || ""];
        for (var i = 0; i < languages.length; i++) {
            if (/^zh/i.test(languages[i])) return "zh";
        }
        return "en";
    }

    function applyLang(lang) {
        root.setAttribute("data-lang", lang);
        root.setAttribute("lang", lang === "zh" ? "zh-Hans" : "en");
        document.title = "OverLingo — " + TAGLINE[lang];
        renderDownload();
        restartHero();
        showClips();
    }

    function each(selector, visit) {
        Array.prototype.forEach.call(document.querySelectorAll(selector), visit);
    }

    // Download buttons: point at the exact asset for this platform once the release is known.
    var release = null;
    var RELEASES = "https://github.com/Deanwfy/OverLingo/releases/latest";

    function platform() {
        var ua = navigator.userAgent;
        var data = navigator.userAgentData;
        var os = data && data.platform ? data.platform : navigator.platform || "";
        if (/mac/i.test(os) || /Macintosh/.test(ua)) return "mac";
        if (/win/i.test(os) || /Windows/.test(ua)) return "win";
        return "other";
    }

    var TEXT = {
        en: { mac: "for macOS", win: "for Windows", other: "latest release", arm: "Apple Silicon" },
        zh: { mac: "macOS 版", win: "Windows 版", other: "最新版本", arm: "Apple Silicon" }
    };
    // Every asset in a release, keyed by how the menu labels it.
    var ASSETS = [
        { id: "macArm", os: "macOS", chip: "Apple Silicon", pattern: /aarch64\.dmg$/ },
        { id: "macIntel", os: "macOS", chip: "Intel", pattern: /x64\.dmg$/ },
        { id: "winX64", os: "Windows", chip: "x64", pattern: /x64-setup\.exe$/ },
        { id: "winArm", os: "Windows", chip: "ARM64", pattern: /arm64-setup\.exe$/ },
        { id: "msiX64", os: "Windows", chip: "x64", note: "MSI", pattern: /x64_.*\.msi$/ },
        { id: "msiArm", os: "Windows", chip: "ARM64", note: "MSI", pattern: /arm64_.*\.msi$/ }
    ];

    function url(item) {
        if (release) {
            for (var i = 0; i < release.assets.length; i++) {
                if (item.pattern.test(release.assets[i].name)) return release.assets[i].browser_download_url;
            }
        }
        return RELEASES;
    }

    // A file downloads in place; the releases page, like every link that leaves, opens a new tab.
    function point(a, href) {
        a.href = href;
        if (href === RELEASES) {
            a.target = "_blank";
            a.rel = "noopener";
        } else {
            a.removeAttribute("target");
        }
    }

    // The page has two download blocks, at the top and at the end.
    function renderDownload() {
        var t = TEXT[root.getAttribute("data-lang")];
        var os = platform();
        var main = os === "mac" ? "macArm" : os === "win" ? "winX64" : null;
        var label = os === "mac" ? t.mac + " (" + t.arm + ")" : os === "win" ? t.win + " (x64)" : t.other;

        each(".version", function (version) {
            version.textContent = release ? release.tag_name + " · " : "";
        });
        each(".download", function (block) {
            var primary = block.querySelector(".primary");
            var list = block.querySelector(".others-list");
            block.querySelector(".label").textContent = label;
            point(primary, RELEASES);
            list.textContent = "";
            ASSETS.forEach(function (item) {
                if (item.id === main) {
                    point(primary, url(item));
                    return;
                }
                var a = document.createElement("a");
                point(a, url(item));
                a.textContent = item.os + " · " + item.chip;
                if (item.note) {
                    var small = document.createElement("small");
                    small.textContent = item.note;
                    a.appendChild(small);
                }
                list.appendChild(a);
            });
        });
    }

    // First screen: the product's one line is heard in one language after another, and each
    // time it is subtitled in the visitor's. index.html holds it in both of the page's languages.
    // A heard line has to fit the mint bubble in one row on a desktop, or the page jumps.
    function both(node) {
        return {
            en: node.querySelector('[lang="en"]').textContent.trim(),
            zh: node.querySelector('[lang="zh-Hans"]').textContent.trim()
        };
    }
    var hero = {
        name: document.getElementById("hero-lang"),
        line: document.getElementById("hero-line"),
        first: document.getElementById("hero-sub1"),
        second: document.getElementById("hero-sub2")
    };
    var TAGLINE = both(document.querySelector("h1"));
    var SUBTITLE = [both(hero.first), both(hero.second)];
    var HEARD = [
        { lang: "en", zh: "英语", en: "English", text: TAGLINE.en },
        { lang: "zh-Hans", zh: "中文", en: "Chinese", text: TAGLINE.zh },
        { lang: "ja", zh: "日语", en: "Japanese", text: "リアルタイム双方向翻訳字幕" },
        { lang: "ko", zh: "韩语", en: "Korean", text: "실시간 양방향 번역 자막" },
        { lang: "es", zh: "西班牙语", en: "Spanish", text: "Traducción bidireccional en vivo" }
    ];
    var TICK = 60;
    var REST = 45;
    var typing = { line: 0, tick: 0, timer: null };

    function heroLine() {
        var lang = root.getAttribute("data-lang");
        var foreign = HEARD.filter(function (line) { return line.lang.slice(0, 2) !== lang; });
        var heard = foreign[typing.line % foreign.length];
        var subtitle = [SUBTITLE[0][lang], SUBTITLE[1][lang]];
        var rate = lang === "zh" ? 1 : 2;
        return {
            name: heard[lang],
            lang: heard.lang,
            heard: heard.text,
            subtitle: subtitle,
            rate: rate,
            typed: heard.text.length + Math.ceil((subtitle[0].length + subtitle[1].length) / rate)
        };
    }

    // The subtitle of the line before stays up until the new line has been heard.
    function drawHero() {
        var now = heroLine();
        var shown = typing.tick < now.heard.length ? Infinity : (typing.tick - now.heard.length) * now.rate;
        hero.name.textContent = now.name;
        hero.line.lang = now.lang;
        hero.line.textContent = now.heard.slice(0, typing.tick);
        hero.first.textContent = now.subtitle[0].slice(0, shown);
        hero.second.textContent = now.subtitle[1].slice(0, Math.max(0, shown - now.subtitle[0].length));
    }

    function stepHero() {
        if (typing.tick < heroLine().typed + REST) {
            typing.tick++;
        } else {
            typing.line++;
            typing.tick = 0;
        }
        drawHero();
    }

    // Starts on the first line already in full, as the page showed it, so nothing blinks.
    function restartHero() {
        if (reduceMotion) return;
        typing.line = 0;
        typing.tick = heroLine().typed;
        drawHero();
    }

    function playHero(on) {
        clearInterval(typing.timer);
        typing.timer = on ? setInterval(stepHero, TICK) : null;
    }

    // play() is refused when a pause or a new source overtakes it, which is fine.
    function play(clip) {
        var started = clip.play();
        if (started) started.catch(function () {});
    }

    // Each recording exists once per language, and is fetched only as it comes near.
    function loadClip(clip) {
        var file = "assets/" + clip.getAttribute("data-clip") + "-" + root.getAttribute("data-lang");
        var playing = !clip.paused;
        clip.poster = file + ".webp";
        clip.src = file + ".mp4";
        if (playing) play(clip);
    }

    function showClips() {
        each("video[src]", loadClip);
    }

    applyLang(currentLang());

    // A recording plays while it is in view. Reduced motion leaves it to the visitor.
    if (animated) {
        var near = new IntersectionObserver(function (entries) {
            entries.forEach(function (entry) {
                if (!entry.isIntersecting) return;
                loadClip(entry.target);
                near.unobserve(entry.target);
            });
        }, { rootMargin: "600px 0px" });
        var inView = new IntersectionObserver(function (entries) {
            entries.forEach(function (entry) {
                if (entry.isIntersecting) play(entry.target);
                else entry.target.pause();
            });
        }, { threshold: 0.4 });
        each("video[data-clip]", function (clip) {
            near.observe(clip);
            inView.observe(clip);
        });
        new IntersectionObserver(function (entries) {
            playHero(entries[entries.length - 1].isIntersecting);
        }).observe(hero.line);
    } else {
        each("video[data-clip]", function (clip) {
            loadClip(clip);
            clip.controls = true;
        });
    }

    var toggle = document.getElementById("lang-toggle");
    if (toggle) toggle.addEventListener("click", function () {
        var next = root.getAttribute("data-lang") === "zh" ? "en" : "zh";
        try { localStorage.setItem(STORAGE_KEY, next); } catch (_) {}
        applyLang(next);
    });

    document.addEventListener("click", function (event) {
        each(".others[open]", function (menu) {
            if (!menu.contains(event.target)) menu.removeAttribute("open");
        });
    });

    fetch("https://api.github.com/repos/Deanwfy/OverLingo/releases/latest", {
        headers: { Accept: "application/vnd.github+json" }
    })
        .then(function (response) { return response.ok ? response.json() : null; })
        .then(function (json) {
            if (json && json.assets) { release = json; renderDownload(); }
        })
        .catch(function () {});

    if (animated) {
        var revealed = new IntersectionObserver(function (entries) {
            entries.forEach(function (entry) {
                if (!entry.isIntersecting) return;
                entry.target.classList.add("shown");
                revealed.unobserve(entry.target);
            });
        }, { rootMargin: "0px 0px -10% 0px" });
        each("main .ask, main .detail, .desk, .tray, .steps li, .faq h2, .faq dl > div, .closing .ask, .offer", function (part) {
            part.classList.add("reveal");
            revealed.observe(part);
        });
    }
})();
