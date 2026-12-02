let customPrompts = null;

function isLocal(){
    return window.location.origin.startsWith("file://") || window.location.origin.startsWith("http://127.0.0.1");
}

async function getDiscoveredHosts(){
    return new Promise(async (resolve, reject) => {
        let servers = await fetch("/servers", {
            signal: AbortSignal.timeout(2000)
        });
        resolve(servers.json())
    })
}

async function getSavedServers(container) {
    showHeader();
    if (!container) return console.warn("No container supplied!");
    selectNavEntry(getNavEntryElement(0))

    container.innerHTML = `<div class="serverList"></div>`;
    let serverListElement = container.querySelector(".serverList");

    // only show loading bar if servers can be visible
    if(serverListElement) showLoadingBar()

    let servers = isLauncher() ? await Client().GetServers() : {};
    if(typeof servers === "string") servers = JSON.parse(servers || "{}"); // android bridge fix

    let remoteServers = [];

    // if not connected to an instance. using file:// url...
    if (!isLocal()) {
        const discovered = await getDiscoveredHosts();
        remoteServers = Array.isArray(discovered?.servers) ? discovered.servers : [];
    }

    const mergedServers = { ...(servers || {}) };

    for (const server of remoteServers) {
        if (!server?.address) continue;

        if (!mergedServers[server.address]) {
            mergedServers[server.address] = {
                address: server.address
            };
        }
    }

    await renderServersList(serverListElement, mergedServers);
    if(serverListElement)  stopLoadingBar()
}

function submitServerUI(){
    customPrompts.showPrompt(
        `Submit Server`,
        `
         <div class="prompt-form-group">
             <p>
                You can submit servers and if valid and verified they will be added to the discovery list.
             </p>
         </div>
         
         <div class="prompt-form-group">
            <input class="prompt-input" autocomplete="off" type="text" name="address" id="address" placeholder="Enter the server url" value="">
         </div>
        `,
        async function (values) {
            let address = values?.address;

            if (address && address.length > 0) {
                submitServer(address)
            }

            if (!address) {
                submitServerUI();
            }
        }
    )
}

async function submitServer(host){
    if(!host || isLocal()) return;
    let extractedHost = extractHost(host);

    // lets give the user some feedback
    showSystemMessage({
        title: "Checking server...",
        text: "",
        icon: "info",
        img: null,
        type: "info",
        duration: 4000
    });
    let isValidHost = await testHost(extractedHost);

    if(isValidHost){
        let submitInfo = await fetch(`/servers/add/${encodeURIComponent(extractedHost)}`, {
            method: "POST"
        })

        let submitData = await submitInfo.json();

        if(submitInfo.status === 200){
            showSystemMessage({
                title: "Server submitted!",
                text: "",
                icon: "success",
                img: null,
                type: "success",
                duration: 4000
            });

            getSavedServers();
        }
        else{
            showSystemMessage({
                title: "Server not submitted",
                text: submitData?.error,
                icon: "error",
                img: null,
                type: "error",
                duration: 10000
            });
        }
    }
    else{
        showSystemMessage({
            title: "Server not found",
            text: "The url doesnt seem to be a DCTS server or discovery was disabled",
            icon: "error",
            img: null,
            type: "error",
            duration: 10000
        });
    }
}

async function updateLocalServerInfo(address){
    let fetchedServerInfo = await fetchServerInfo(address);
    if(fetchedServerInfo?.version){
        await Client().SaveServer(address, fetchedServerInfo);
    }
}

async function renderServersList(container, servers) {
    const list = container;
    if (!list) return console.warn("No list found to display items in");

    list.innerHTML = "";

    for (let server in servers) {
        let address = server;
        let serverObj = servers[address];

        serverObj ??= {};
        let hasStoredInfo = Object.keys(serverObj).length > 0;
        if (!hasStoredInfo) {
            let fetchedInfo = await fetchServerInfo(address);
            if (fetchedInfo && typeof fetchedInfo === "object") Object.assign(serverObj, fetchedInfo);
            if (fetchedInfo?.version && isLauncher()) Client().SaveServer(address, fetchedInfo);
        }

        if (!serverObj || serverObj.length <= 0) {
            list.innerHTML = "<p>No servers found :(</p>"
            continue;
        }

        const idx = list.children.length;
        if (serverObj?.serverinfo?.error) continue;

        const versionText = encodePlainText(String(serverObj?.version || "?"));
        const card = document.createElement("div");

        card.className = "server-card";
        card.setAttribute("address", address)
        card.style.setProperty("--reveal-delay", `${idx * 200}ms`);

        let voipEnabled = serverObj?.voip ?? serverObj?.turn;
        let isHomeServer = await isLauncher() ? await Client().GetHomeServer() === address : false
        let safeAddress = ChatTools.Sanitize.stripHTML(address).replace(/['"\\]/g, "");
        let bannerUrl = serverObj?.banner ?? serverObj?.home?.banner_url;
        let safeBannerCss = encodePlainText(`url(${JSON.stringify(String(getFixedUrl(address, bannerUrl) ?? ""))})`);
        let serverAbout = serverObj?.about ?? serverObj?.home?.about;

        card.innerHTML = `
             <div class="banner" style="background-image:${safeBannerCss}">
                <p class="name">${encodePlainText(truncateString(serverObj?.name || address, 25))}</p>
                
                 <div class="features">
                    ${voipEnabled ? `<div id="turn-vc" class="feature" title="Voice chat suported">${Icon.display("mic")}</div>` : ""}
                    ${voipEnabled ? `<div id="turn-ss" class="feature" title="Screensharing supported">${Icon.display("screenshare")}</div>` : ""}
                    <div class="feature" title="Version ${versionText}">${Icon.display("tag")}</div>                    
                    <div onclick="setHomeServer('${safeAddress}')" id="turn-ss" class="feature ${isHomeServer ? `home-server`: ""}" title="${isHomeServer ? "Your home server" : "Set as home server" }">${Icon.display("star")}</div>
                  </div>
              </div>        
        
              <div class="about">${sanitizeHtmlForRender(serverAbout ?? "No info found.")}</div>
        
              <div class="footer">
                <label class="online">
                    ${serverObj?.slots?.online ? encodePlainText(serverObj?.slots?.online) : "0"} / ${encodePlainText(serverObj?.slots?.limit)} Online • ${encodePlainText(serverObj?.slots?.reserved)} reserved
                </label>
                                
                <div class="buttons">
                    <!--<a class="joinButton delete" onclick="deleteServer('${extractHost(address)}')">&#128465;</a>-->
                    <a class="joinButton" href="${getProtocol(address)}://${address}">Join</a>
                </div>
                
              </div>
            `;

        list.appendChild(card);

        if(hasStoredInfo){
            lazyFetchAndUpdateServerCard(address)
            updateLocalServerInfo(address)
        }

        setTimeout(() => card.classList.add("reveal"), idx * 200);
    }
}

async function setHomeServer(address){
    if(!address) throw new Error("No address provided!");

    let currentAlias = await Client().GetAlias() ?? await getGid();
    let currentHomeserver = await Client().GetHomeServer();
    let currentAddress = `${currentAlias}@${currentHomeserver}`;

    // if we're already using the a server we clicked on then we dont
    // really need to do anything. why would we anyway?
    if(address === currentHomeserver) return;

    // craft new address info in case the user changes so a preview is being shown
    let newAlias = ChatTools.Sanitize.truncateText(await getGid(), 6);
    let newHomeServer = address;
    let newAddress = `${newAlias}@${newHomeServer}`;

    customPrompts.showConfirm({
        title: "Change home server?",
        text: `
            <p>
                Are you sure you want to change your home server to '<span class="highlight">${ChatTools.Sanitize.stripHTML(address)}</span>' ?
            </p>
            <ul>
                <li>
                    Your current address: <span class="highlight">${ChatTools.Sanitize.stripHTML(currentAddress)}</span>
                </li>
                <li>
                    Your new address: <span class="highlight">${ChatTools.Sanitize.stripHTML(newAddress)}</span>
                </li>
            </ul>
            
            <i>
                <b>Note:</b> Changing home servers will reset your alias and its not guaranteed that your previous alias is available on other servers!
            </i>
        `},
        [
            ["Yes", "error"],
            ["Cancel", null]
        ],
        async (value) => {
            if(value === "yes"){
                // reload is easier than taking care of the connections and states lol
                await Client().SetHomeServer(extractHost(address));
                window.location.reload();
            }
        }
    )
}

async function deleteServer(ip) {
    customPrompts.showConfirm({
        title: "Delete server?",
        text: "Are you sure you want to delete this server?",
    },
    [
        ["Yes", "error"],
        ["No", null]
    ]
        ,
        async(values) => {
            if(values === "yes"){
                await Client().DeleteServer(ip)
                getSavedServers(document.querySelector('.serverlistingContainer'))
            }
    })
}

document.addEventListener('DOMContentLoaded', async () => {
    customPrompts = new Prompt();
    ChatTools.Media.mediaResolver = async (url) => {
        try{
            let homeServer = extractHost(getHomeSocket().host);
            console.log(`${getProtocol(homeServer)}://${homeServer}/proxy?url=${url}`)
            let req = await fetch(`${getProtocol(homeServer)}://${homeServer}/proxy?url=${url}`)
            console.log(await req.json())
        }
        catch(err){
            console.error(err);
        }

        return "";
    }

    ChatTools.Media.metaResolver = async () => {
        return {

        };
    }

    // default server lol
    if(await Client().GetHomeServer()?.trim?.length === 0) await Client().SetHomeServer("chat.dcts.community");

    // connect to it
    await connectToSocketHost(await Client().GetHomeServer());

    ensureDomPurify();
    buildNavHTML(true);
    getSavedServers(getContentElement())

    //loadAccount()
    //loadAccount("chat.network-z.com", "zainifer")

    // only if local for now.
    if(isLocal()){
        setUnreadChatsInNav();
    }

    registerSwipingHandles();
    selectNavEntry(getNavEntryElement(0))
});

async function setUnreadChatsInNav(){
    // update chas nav icon with badge without loading shit
    let unreadChats = await getUnreadChats();
    let unreadChatsCount = Object.keys(unreadChats ?? {}).length;
    if(unreadChatsCount > 0) setChatNavBadgeCount(unreadChatsCount);

    // show some indicator that you have new messages
    let inboxResult = await fetchMessengerChats(await Client().GetLastOnline()).catch(e => {
        console.warn("Could not fetch messenger inbox yet:", e);
        return null;
    });
    if(inboxResult?.inbox > 0){
        setChatNavBadgeCount(inboxResult?.inbox)
    }
}

function registerSwipingHandles(){
    if(MobilePanel.isMobile()){
        MobilePanel.initSwipe();

        // left swipe
        MobilePanel.onSwipe("left", async () => {
            onGeneralSwipe();

            // chats
            if(getSelectedNavEntry() === getNavEntryElement(0)) return getNavEntryElement(1).click();
            // settings
            if(getSelectedNavEntry() === getNavEntryElement(1)) return getNavEntryElement(2).click();
        });

        // right swipe lol
        MobilePanel.onSwipe("right", () => {
            onGeneralSwipe();

            // chats
            if(getSelectedNavEntry() === getNavEntryElement(2)) return getNavEntryElement(1).click();
            // servers
            if(getSelectedNavEntry() === getNavEntryElement(1)) return getNavEntryElement(0).click();
        });

        // general actions
        function onGeneralSwipe(){
            showNavigation()
        }
    }
}

function showHeader(){
    if(!MobilePanel.isMobile()) return;
    getHeaderElement().style.display = "flex";
}

function hideHeader(){
    if(!MobilePanel.isMobile()) return;
    getHeaderElement().style.display = "none";
}


function showNavigation(){
    if(getNavElement()?.classList?.contains("hide")) getNavElement().classList.remove("hide");
}

function truncateString(value, length) {
    // should update it at some point to use .substring instead lol was easier when i think about it
    if (typeof value === "string" && value.length > 0 && length > 0) {
        let splitted = value.split("")
        let newText = "";

        let difference = value.length - length;
        let iterateLength = 0;

        if (difference <= 0) iterateLength = value.length;
        if (difference > 0) iterateLength = value.length - difference;

        for (let i = 0; i < iterateLength; i++) {
            newText += `${splitted[i]}`
        }

        if (iterateLength !== value.length) {
            newText += "..";
        }

        return newText;
    }

    return value;
}

const sessionRequestsInFlight = new Map();

async function getSessionIdFromHost(host){
    if(!host) throw new Error("Cant get session from host")

    let key = extractHost(host);
    if (sessionRequestsInFlight.has(key)) return await sessionRequestsInFlight.get(key);

    let request = getSessionIdFromHostUncached(host);
    sessionRequestsInFlight.set(key, request);
    try {
        return await request;
    } finally {
        sessionRequestsInFlight.delete(key);
    }
}

async function getSessionIdFromHostUncached(host){
    if(!host) throw new Error("Cant get session from host")

    // if session already exists, check if valid
    let existingSession = await Client().GetSession(extractHost(host));
    if(existingSession){
        let existingSessionCheckRes = await verifySessionId(host, existingSession);

        if(existingSessionCheckRes?.error === null && existingSessionCheckRes){
            return await existingSession ?? null;
        }

        return await requestChallenge();
    }
    // if there is session saved or invalid just get a new one and save it
    else{
        return await requestChallenge();
    }

    async function requestChallenge(){
        let requestedChallenge = await requestSessionChallenge(host);
        if(!requestedChallenge) throw new Error("couldnt request challenge")

        let solvedChallenge = await solveSessionChallenge(requestedChallenge, host);
        if(!solvedChallenge) throw new Error("couldnt get solved challenge")

        if(solvedChallenge?.error === null && solvedChallenge?.sessionId){
            await Client().SaveSession(extractHost(host), solvedChallenge.sessionId)
            return solvedChallenge.sessionId;
        }
    }
}

async function requestSessionChallenge(host){
    if(!host) throw new Error("Cant get session challenge from host");

    let request = await fetch(`${getProtocol(host)}://${host}/dSyncAuth/login`, {
        method: "POST",
        headers: {
            "content-type": "application/json"
        },
        signal: AbortSignal.timeout(8000),
        body: JSON.stringify({
            publicKey: await Client().GetPublicKey(),
        })
    })

    if(request.status === 200){
        return await request.json() ?? null;
    }
    else{
        return null;
    }
}

async function solveSessionChallenge(challengeData, host){
    if(!challengeData) throw new Error("Challenge not supplied retard!")
    if(!host) throw new Error("No host supplied either in solveSessionChallenge dumfak!")

    let challenge = challengeData.challenge;
    let solution = await Client().DecryptData(challenge.method, challenge.encKey, challenge.iv, challenge.tag, challenge.ciphertext);

    if(solution){
        let request = await fetch(`${getProtocol(host)}://${host}/dSyncAuth/verify`, {
            method: "POST",
            headers: {
                "content-type": "application/json"
            },
            signal: AbortSignal.timeout(8000),
            body: JSON.stringify({
                identifier: challengeData.identifier,
                solution,
                publicKey: await Client().GetPublicKey(),
            })
        })

        if(request.status === 200){
            return await request.json() ?? null;
        }
    }
}

async function verifySessionId(host, sessionId){
    if(!host) throw new Error("host not supplied retard!")
    if(!sessionId) throw new Error("No sessionId supplied either in verifySessionId dumfak!")

    let request = await fetch(`${getProtocol(host)}://${host}/dSyncAuth/verify/session`, {
        method: "POST",
        mode: 'cors',
        headers: {
            "content-type": "application/json"
        },
        signal: AbortSignal.timeout(8000),
        body: JSON.stringify({
            sessionId,
            publicKey: await Client().GetPublicKey(),
        })
    })

    if(request.status === 200){
        return await request.json() ?? null;
    }
    else{
        return null;
    }
}