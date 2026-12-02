(function () {
    function QRCode(element, options) {
        if (typeof element === "string") element = document.getElementById(element);
        if (typeof options === "string") options = { text: options };
        this._el = element;
        this._options = options || {};
        if (this._options.text) this.makeCode(this._options.text);
    }

    QRCode.prototype.makeCode = function (text) {
        var el = this._el;
        if (!el || typeof window.__dctsQrSvg !== "function") return;
        window.__dctsQrSvg(text).then(function (svg) {
            el.innerHTML = svg;
            var s = el.querySelector("svg");
            if (s) { s.style.width = "100%"; s.style.height = "auto"; s.style.maxWidth = "512px"; }
        }).catch(function (e) { console.error("QR code rendering failed", e); });
    };

    QRCode.prototype.clear = function () { if (this._el) this._el.innerHTML = ""; };

    QRCode.CorrectLevel = { L: 1, M: 0, Q: 3, H: 2 };
    window.QRCode = QRCode;
})();
