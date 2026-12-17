(function () {
  var THEME_KEY = 'ai-cleaner-theme';
  var LANG_KEY = 'ai-cleaner-lang';
  var listeners = [];

  function readStore(key) {
    try {
      return window.localStorage.getItem(key);
    } catch (_err) {
      return null;
    }
  }

  function writeStore(key, value) {
    try {
      window.localStorage.setItem(key, value);
    } catch (_err) {
      // Ignore storage failures in private browsing
    }
  }

  function normalizeTheme(val) {
    return val === 'light' || val === 'dark' ? val : null;
  }

  function normalizeLang(val) {
    return val === 'zh' || val === 'en' ? val : null;
  }

  function detectInitialTheme() {
    var params = new URLSearchParams(window.location.search);
    var urlTheme = normalizeTheme(params.get('theme'));
    if (urlTheme) {
      writeStore(THEME_KEY, urlTheme);
      return urlTheme;
    }
    return normalizeTheme(readStore(THEME_KEY)) || 'dark';
  }

  function detectInitialLang() {
    var params = new URLSearchParams(window.location.search);
    var urlLang = normalizeLang(params.get('lang'));
    if (urlLang) {
      writeStore(LANG_KEY, urlLang);
      return urlLang;
    }
    var stored = normalizeLang(readStore(LANG_KEY));
    if (stored) return stored;
    var nav = (navigator.language || navigator.userLanguage || '').toLowerCase();
    return nav.indexOf('zh') !== -1 ? 'zh' : 'en';
  }

  var state = {
    theme: detectInitialTheme(),
    lang: detectInitialLang(),
  };

  function apply() {
    var root = document.documentElement;
    root.dataset.theme = state.theme;
    root.dataset.lang = state.lang;
    root.lang = state.lang === 'zh' ? 'zh-CN' : 'en';
  }

  function notify() {
    apply();
    for (var i = 0; i < listeners.length; i += 1) {
      try {
        listeners[i]({ theme: state.theme, lang: state.lang });
      } catch (_err) {
        // Keep other listeners running
      }
    }
  }

  apply();

  window.AICleanerPrefs = {
    getTheme: function () {
      return state.theme;
    },
    setTheme: function (theme) {
      var next = normalizeTheme(theme);
      if (!next || next === state.theme) return state.theme;
      state.theme = next;
      writeStore(THEME_KEY, next);
      notify();
      return state.theme;
    },
    toggleTheme: function () {
      return this.setTheme(state.theme === 'dark' ? 'light' : 'dark');
    },
    getLang: function () {
      return state.lang;
    },
    setLang: function (lang) {
      var next = normalizeLang(lang);
      if (!next || next === state.lang) return state.lang;
      state.lang = next;
      writeStore(LANG_KEY, next);
      notify();
      return state.lang;
    },
    toggleLang: function () {
      return this.setLang(state.lang === 'zh' ? 'en' : 'zh');
    },
    subscribe: function (fn) {
      if (typeof fn === 'function') {
        listeners.push(fn);
      }
      return function () {
        listeners = listeners.filter(function (item) {
          return item !== fn;
        });
      };
    },
    apply: apply,
  };
})();
