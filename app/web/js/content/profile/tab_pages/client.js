async function loadClientSettings() {
    let hasGpu = typeof Client().GetHardwareAcceleration === "function";
    let hasUpdates = typeof Client().GetUpdateStatus === "function";

    if (!hasGpu && !hasUpdates) {
        getTabContentPage().insertAdjacentHTML("beforeend", `<p>This client has no settings yet.</p>`);
        return;
    }

    if (hasGpu) {
        let gpu = await Client().GetHardwareAcceleration();
        let description = gpu?.supported
            ? "Uses the graphics card to render the app. Turn it off if you see flickering, black screens or other display glitches."
            : "Not available on this platform.";

        getTabContentPage().insertAdjacentElement(
            "beforeend",
            JsonEditor.getSettingElement(!!gpu?.enabled, "Hardware acceleration", description, async (value) => {
                let status = await Client().SetHardwareAcceleration(!!value);
                if (status?.restartRequired) askForClientRestart();
            }, {
                disabled: !gpu?.supported,
            })
        );
    }

    if (hasUpdates) {
        let update = await Client().GetUpdateStatus();
        let version = ChatTools.Sanitize.stripHTML(update?.version ?? "");
        let description = update?.supported
            ? `Installs new versions automatically.<br>Current version: <span class="highlight">${version}</span>`
            : `Not available on this platform.<br>Current version: <span class="highlight">${version}</span>`;

        getTabContentPage().insertAdjacentElement(
            "beforeend",
            JsonEditor.getSettingElement(!!update?.enabled, "Automatic updates", description, async (value) => {
                await Client().SetAutoUpdate(!!value);
            }, {
                disabled: !update?.supported,
            })
        );
    }
}

function askForClientRestart() {
    customPrompts.showConfirm({
            title: "Restart required",
            text: `<p>The change takes effect after restarting DCTS.</p>`
        },
        [
            ["Restart now", "success"],
            ["Later", null]
        ],
        async (value) => {
            if (value === "restart now") await Client().RestartApp();
        }
    );
}

let clientUpdatePromptShown = false;

function showClientUpdatePrompt(version) {
    if (clientUpdatePromptShown || typeof customPrompts === "undefined") return;
    clientUpdatePromptShown = true;

    let isMobile = /Android/i.test(navigator.userAgent);
    customPrompts.showConfirm({
            title: "Update available",
            text: isMobile
                ? `<p>DCTS ${ChatTools.Sanitize.stripHTML(version)} is available.</p>`
                : `<p>DCTS ${ChatTools.Sanitize.stripHTML(version)} is ready. It will be installed the next time you close the app.</p>`
        },
        [
            [isMobile ? "Install" : "Restart now", "success"],
            ["Later", null]
        ],
        async (value) => {
            if (value === "install" || value === "restart now") {
                try {
                    await Client().InstallUpdate();
                } catch (e) {
                    console.error("update failed", e);
                }
            }
        }
    );
}

setTimeout(async () => {
    if (typeof Client !== "function" || typeof Client()?.GetUpdateStatus !== "function") return;
    try {
        let update = await Client().GetUpdateStatus();
        if (update?.available) showClientUpdatePrompt(update.available);
    } catch {}
}, 5000);
