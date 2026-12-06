window.Roblox = window.Roblox || {};
Roblox.Launch = Roblox.Launch || {};

Roblox.Launch._isIDE = null;
Roblox.Launch._isRobloxBrowser = null;
Roblox.Launch._activeModalId = null;
Roblox.Launch._cancelled = false;

Roblox.Launch.isIDE = function () {
	if (Roblox.Launch._isIDE === null) {
		Roblox.Launch._isIDE = false;
		Roblox.Launch._isRobloxBrowser = false;
		if (window.external) {
			try {
				if (window.external.IsRobloxIDE !== undefined) {
					Roblox.Launch._isIDE = !!window.external.IsRobloxIDE;
					Roblox.Launch._isRobloxBrowser = true;
				}
			} catch (ex) {}
		}
	}
	return Roblox.Launch._isIDE;
};

Roblox.Launch._setModalState = function (panelId, activeStateId) {
	var panel = document.getElementById(panelId);
	if (!panel) return;
	var states = ["Requesting", "Waiting", "Loading", "Joining", "Error", "Expired", "GameEnded", "GameFull"];
	for (var i = 0; i < states.length; i++) {
		var el = panel.querySelector("#" + states[i]);
		if (el) {
			el.style.display = states[i] === activeStateId ? "inline" : "none";
		}
	}
};

Roblox.Launch._showModal = function (panelId) {
	var bg = document.getElementById("PlaceLauncherModalBackground");
	var panel = document.getElementById(panelId);
	if (!panel) return;
	Roblox.Launch._activeModalId = panelId;
	Roblox.Launch._cancelled = false;
	if (bg) bg.style.display = "block";
	panel.style.display = "block";
};

Roblox.Launch.CloseModal = function (panelId) {
	var id = panelId || Roblox.Launch._activeModalId;
	Roblox.Launch._cancelled = true;
	var bg = document.getElementById("PlaceLauncherModalBackground");
	if (bg) bg.style.display = "none";
	if (id) {
		var panel = document.getElementById(id);
		if (panel) panel.style.display = "none";
	}
	Roblox.Launch._activeModalId = null;
};

Roblox.Launch._dispatchLaunch = function (data) {
	if (Roblox.Launch.isIDE()) {
		try {
			var app = window.external.GetApp();
			var workspace = app.CreateGame(2);
			workspace.ExecUrlScript(data.joinScriptUrl);
			return true;
		} catch (ex) {
			return false;
		}
	}
	if (data.launchUrl) {
		window.location.href = data.launchUrl;
		return true;
	}
	return false;
};

Roblox.Launch._request = function (panelId, endpointUrl) {
	Roblox.Launch._showModal(panelId);
	Roblox.Launch._setModalState(panelId, "Requesting");

	var xhr = new XMLHttpRequest();
	xhr.open("GET", endpointUrl, true);
	xhr.setRequestHeader("Accept", "application/json");
	xhr.onreadystatechange = function () {
		if (xhr.readyState !== 4 || Roblox.Launch._cancelled) return;
		if (xhr.status === 401) {
			window.location.href = "/Login/Default.aspx?ReturnUrl=" + encodeURIComponent(window.location.pathname + window.location.search);
			return;
		}
		var data = null;
		try {
			data = JSON.parse(xhr.responseText);
		} catch (ex) {}
		if (!data) {
			Roblox.Launch._setModalState(panelId, "Error");
			return;
		}
		if (data.status === 2) {
			Roblox.Launch._setModalState(panelId, "Joining");
			Roblox.Launch._dispatchLaunch(data);
			window.setTimeout(function () {
				if (!Roblox.Launch._cancelled) {
					Roblox.Launch.CloseModal(panelId);
				}
			}, 3000);
		} else if (data.status === 3) {
			Roblox.Launch._setModalState(panelId, "Expired");
		} else if (data.status === 5) {
			Roblox.Launch._setModalState(panelId, "GameEnded");
		} else if (data.status === 6) {
			Roblox.Launch._setModalState(panelId, "GameFull");
		} else {
			Roblox.Launch._setModalState(panelId, "Error");
		}
	};
	xhr.send();
};

Roblox.Launch.RequestGame = function (panelId, placeId) {
	Roblox.Launch._request(panelId, "/Game/PlaceLauncher.ashx?request=RequestGame&placeId=" + encodeURIComponent(placeId));
};

Roblox.Launch.RequestGameJob = function (panelId, placeId, jobId) {
	Roblox.Launch._request(
		panelId,
		"/Game/PlaceLauncher.ashx?request=RequestGameJob&placeId=" + encodeURIComponent(placeId) + "&jobId=" + encodeURIComponent(jobId)
	);
};

Roblox.Launch.StartSolo = function (panelId, placeId) {
	Roblox.Launch._request(panelId, "/Game/PlaceLauncher.ashx?request=RequestSolo&placeId=" + encodeURIComponent(placeId));
};

Roblox.Launch.StartEdit = function (panelId, placeId) {
	Roblox.Launch._request(panelId, "/Game/PlaceLauncher.ashx?request=RequestEdit&placeId=" + encodeURIComponent(placeId));
};
