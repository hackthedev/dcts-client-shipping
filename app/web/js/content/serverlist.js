async function lazyFetchAndUpdateServerCard(address) {
    let serverCard = getServerCardElementFromAddress(address)
    if(!serverCard) return;

    let serverObj = await fetchServerInfo(address);
    if(!serverObj || typeof serverObj !== "object") return;

    let rawBannerUrl = serverObj?.banner ?? serverObj?.home?.banner_url;
    let bannerUrl = null;

    if (rawBannerUrl?.startsWith("/upload"))  bannerUrl = `${getProtocol(address)}://${extractHost(address)}${rawBannerUrl}`;
    if(rawBannerUrl?.startsWith("https://")) bannerUrl = rawBannerUrl;

    setServerCardName(serverCard, serverObj?.name ?? address)
    setServerCardAbout(serverCard, serverObj?.about ?? serverObj?.home?.about ?? "No info found.")
    setServerCardBanner(serverCard, bannerUrl)
    setServerOnline(serverCard, serverObj)
    setServerCardFeatures(serverCard, await getServerCardFeaturesHTML(serverObj, address))
}

function getServerCardElementFromAddress(address) {
    if (!address) throw new Error("No address provided");
    return document.querySelector(`.layout > .content-container > .content > .serverList .server-card[address="${CSS.escape(address)}"]`)
}

function setServerCardAbout(serverCardElement, about) {
    serverCardElement.querySelector(".about").innerHTML = sanitizeHtmlForRender(about)
}

function setServerCardBanner(serverCardElement, url) {
    if(!url) return;
    serverCardElement.querySelector(".banner").style.backgroundImage = `url(${JSON.stringify(String(url))})`;
}

function setServerOnline(serverCardElement, serverObj) {
    serverCardElement.querySelector(".footer .online").textContent =
        `${serverObj?.slots?.online ?? "0"} / ${serverObj?.slots?.limit ?? ""} Online • ${serverObj?.slots?.reserved ?? ""} reserved`;
}

function setServerCardName(serverCardElement, name) {
    serverCardElement.querySelector(".banner .name").textContent = truncateString(name, 25);
}

function setServerCardFeatures(serverCardElement, html){
    serverCardElement.querySelector(".features").innerHTML = html
}

async function fetchServerInfo(address){
    try{
        let res = await fetch(`${getProtocol(address)}://${extractHost(address)}/discover`, {
            signal: AbortSignal.timeout(5000)
        })

        if(res.status !== 200) return console.warn("Discovery check failed for host ", address);

        let jsonData = await res.json();
        localStorage.setItem(`serverinfo_cache_${address}`, JSON.stringify(jsonData))

        return jsonData?.serverinfo ?? jsonData?.error
    }
    catch(err){
        console.warn(err)

        let stored = isLauncher() ? await Client().GetServer(address) : null;
        if(stored && Object.keys(stored).length > 0) return stored;

        try {
            let cached = JSON.parse(localStorage.getItem(`serverinfo_cache_${address}`));
            return cached?.serverinfo ?? null;
        } catch {
            return null;
        }
    }
}

async function getServerCardFeaturesHTML(serverObj, address) {
    const versionText = encodePlainText(String(serverObj?.version || "?"));
    let isHomeServer = isLauncher() ? await Client().GetHomeServer() === address : false
    let safeAddress = ChatTools.Sanitize.stripHTML(address).replace(/['"\\]/g, "");
    let voipEnabled = serverObj?.voip ?? serverObj?.turn;

    return `
            ${voipEnabled ? `<div id="turn-vc" class="feature" title="Voice chat suported">${Icon.display("mic")}</div>` : ""}
            ${voipEnabled ? `<div id="turn-ss" class="feature" title="Screensharing supported">${Icon.display("screenshare")}</div>` : ""}
            <div class="feature" title="Version ${versionText}">${Icon.display("tag")}</div>
            <div onclick="setHomeServer('${safeAddress}')" id="turn-ss" class="feature ${isHomeServer ? `home-server`: ""}" title="${isHomeServer ? "Your home server" : "Set as home server" }">${Icon.display("star")}</div>
    `
}
