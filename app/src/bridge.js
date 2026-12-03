(function () {
    if (window.top !== window) return;
    if (window.dcts) return;

    var NAMES = __DCTS_NAMES__;

    function invoke(cmd, payload) {
        var internals = window.__TAURI_INTERNALS__;
        if (!internals || typeof internals.invoke !== "function") {
            return Promise.reject(new Error("DCTS bridge not ready"));
        }
        return internals.invoke(cmd, payload);
    }

    function toError(e) {
        if (e instanceof Error) return e;
        return new Error(typeof e === "string" ? e : JSON.stringify(e));
    }

    function call(name, args) {
        var undef = [];
        for (var i = 0; i < args.length; i++) if (args[i] === undefined) undef.push(i);
        return invoke("dcts_call", { name: name, args: args, undef: undef }).then(
            function (r) { return r && r.u === true ? undefined : r ? r.v : r; },
            function (e) { throw toError(e); }
        );
    }

    var api = {};
    NAMES.forEach(function (name) {
        api[name] = function () { return call(name, Array.prototype.slice.call(arguments)); };
    });
    Object.freeze(api);

    Object.defineProperty(window, "dcts", { value: api, writable: false, configurable: false, enumerable: true });

    Object.defineProperty(window, "__dctsQrSvg", {
        value: function (text) { return call("__qr_svg", [String(text)]); },
        writable: false, configurable: false, enumerable: false
    });

    try {
        if (window.trustedTypes && !window.trustedTypes.defaultPolicy) {
            window.trustedTypes.createPolicy("default", {
                createHTML: function (v) { return v; },
                createScript: function (v) { return v; },
                createScriptURL: function (v) { return v; }
            });
        }
    } catch (e) {  }
})();
