(function () {
	function formatTime(seconds) {
		if (!isFinite(seconds) || seconds < 0) return "00:00";
		var total = Math.floor(seconds);
		var mins = Math.floor(total / 60);
		var secs = total % 60;
		return (mins < 10 ? "0" : "") + mins + ":" + (secs < 10 ? "0" : "") + secs;
	}

	function clamp(value, min, max) {
		return Math.max(min, Math.min(max, value));
	}

	function initPlayer(root) {
		var video = root.querySelector(".gv-video");
		var stage = root.querySelector(".gv-stage");
		var playBtn = root.querySelector("[data-gv-play]");
		var fsBtn = root.querySelector("[data-gv-fs]");
		var logoBtn = root.querySelector("[data-gv-menu-toggle]");
		var menu = root.querySelector(".gv-menu");
		var muteItem = root.querySelector("[data-gv-mute]");
		var loopItem = root.querySelector("[data-gv-loop]");
		var restartItem = root.querySelector("[data-gv-restart]");
		var scrubWrap = root.querySelector(".gv-scrub-wrap");
		var railMid = root.querySelector(".gv-rail-m");
		var playedBar = root.querySelector(".gv-played");
		var bufferedBar = root.querySelector(".gv-buffered");
		var thumb = root.querySelector(".gv-thumb");
		var timeLabel = root.querySelector(".gv-time");
		var volWrap = root.querySelector(".gv-vol");
		var volThumb = root.querySelector(".gv-vol-thumb");

		if (!video) return;

		var scrubbing = false;
		var draggingVol = false;

		function updatePlayState() {
			root.classList.toggle("is-playing", !video.paused && !video.ended);
			playBtn.setAttribute("title", video.paused ? "Play" : "Pause");
		}

		function updateTime() {
			var dur = video.duration || 0;
			var cur = video.currentTime || 0;
			var pct = dur > 0 ? clamp((cur / dur) * 100, 0, 100) : 0;
			playedBar.style.width = pct + "%";
			thumb.style.left = pct + "%";
			timeLabel.textContent = formatTime(cur) + " / " + formatTime(dur);
		}

		function updateBuffered() {
			if (!video.duration || !video.buffered || video.buffered.length === 0) return;
			var end = video.buffered.end(video.buffered.length - 1);
			var pct = clamp((end / video.duration) * 100, 0, 100);
			bufferedBar.style.width = pct + "%";
		}

		function updateVolumeUI() {
			var level = video.muted ? 0 : video.volume;
			var maxX = 58;
			volThumb.style.left = Math.round(clamp(level, 0, 1) * maxX) + "px";
			muteItem.classList.toggle("is-checked", video.muted || video.volume === 0);
		}

		function togglePlay() {
			if (video.paused || video.ended) {
				video.play().catch(function () {});
			} else {
				video.pause();
			}
		}

		function seekFromClientX(clientX) {
			if (!video.duration) return;
			var rect = railMid.getBoundingClientRect();
			var ratio = clamp((clientX - rect.left) / rect.width, 0, 1);
			video.currentTime = ratio * video.duration;
			updateTime();
		}

		function setVolumeFromClientX(clientX) {
			var rect = volWrap.getBoundingClientRect();
			var ratio = clamp((clientX - rect.left) / rect.width, 0, 1);
			video.muted = ratio <= 0.01;
			video.volume = ratio;
			updateVolumeUI();
		}

		function toggleFullscreen() {
			if (document.fullscreenElement === root) {
				document.exitFullscreen().catch(function () {});
			} else if (root.requestFullscreen) {
				root.requestFullscreen().catch(function () {});
			}
		}

		stage.addEventListener("click", function () {
			menu.classList.remove("is-open");
			togglePlay();
		});

		playBtn.addEventListener("click", togglePlay);
		fsBtn.addEventListener("click", toggleFullscreen);

		logoBtn.addEventListener("click", function (e) {
			e.stopPropagation();
			menu.classList.toggle("is-open");
		});

		document.addEventListener("click", function (e) {
			if (!menu.contains(e.target) && e.target !== logoBtn) {
				menu.classList.remove("is-open");
			}
		});

		muteItem.addEventListener("click", function () {
			video.muted = !video.muted;
			if (!video.muted && video.volume === 0) video.volume = 0.8;
			updateVolumeUI();
			menu.classList.remove("is-open");
		});

		loopItem.addEventListener("click", function () {
			video.loop = !video.loop;
			loopItem.classList.toggle("is-checked", video.loop);
			menu.classList.remove("is-open");
		});

		restartItem.addEventListener("click", function () {
			video.currentTime = 0;
			video.play().catch(function () {});
			menu.classList.remove("is-open");
		});

		scrubWrap.addEventListener("mousedown", function (e) {
			scrubbing = true;
			seekFromClientX(e.clientX);
		});

		volWrap.addEventListener("mousedown", function (e) {
			draggingVol = true;
			setVolumeFromClientX(e.clientX);
		});

		window.addEventListener("mousemove", function (e) {
			if (scrubbing) seekFromClientX(e.clientX);
			if (draggingVol) setVolumeFromClientX(e.clientX);
		});

		window.addEventListener("mouseup", function () {
			scrubbing = false;
			draggingVol = false;
		});

		video.addEventListener("play", updatePlayState);
		video.addEventListener("pause", updatePlayState);
		video.addEventListener("ended", updatePlayState);
		video.addEventListener("loadedmetadata", updateTime);
		video.addEventListener("timeupdate", updateTime);
		video.addEventListener("progress", updateBuffered);
		video.addEventListener("volumechange", updateVolumeUI);

		video.volume = 0.85;
		updatePlayState();
		updateTime();
		updateVolumeUI();
	}

	document.addEventListener("DOMContentLoaded", function () {
		var players = document.querySelectorAll(".gv-player");
		for (var i = 0; i < players.length; i++) {
			initPlayer(players[i]);
		}
	});
})();
