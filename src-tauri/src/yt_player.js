// Loaded only by the loopback page or an isolated Android WebView.
(() => {
  "use strict";
  const native = expectedParentOrigin === null;
  const token = native ? initial.token : location.hash.slice(1);
  if (!/^[a-f0-9]{64}$/.test(token)) return;
  let player, pending, ready = false, closed = false, playGen = -1, errorCode = null, autoplayBlocked = false;
  function emit() {
    if (closed || playGen < 0) return;
    const state = ready ? player.getPlayerState() ?? -1 : -1;
    if (state === 1) autoplayBlocked = false;
    const data = { token, playGen, ready, state,
      currentTime: ready ? player.getCurrentTime() || 0 : 0, duration: ready ? player.getDuration() || 0 : 0,
      errorCode, autoplayBlocked };
    if (native) MusicState.postMessage(JSON.stringify(data));
    else parent.postMessage(data, expectedParentOrigin);
  }
  function close() {
    closed = true;
    player?.destroy();
    document.body.replaceChildren();
  }
  const number = (v, max) => Number.isFinite(v) && v >= 0 && v <= max;
  function receive(d) {
    if (closed || !d || d.token !== token || !Number.isSafeInteger(d.playGen) || d.playGen < 0 || d.playGen > 4294967295) return;
    const shape = (...fields) => Object.keys(d).every(k => ["token","playGen","cmd",...fields].includes(k));
    if (d.cmd === "open") {
      if (d.playGen <= playGen || !shape("videoId","startSeconds","volume","muted","autoplay","loopTrack") ||
          typeof d.videoId !== "string" || !/^[A-Za-z0-9_-]{11}$/.test(d.videoId) ||
          !Number.isInteger(d.startSeconds) || !number(d.startSeconds,86400) ||
          !Number.isInteger(d.volume) || !number(d.volume,100) ||
          [d.muted,d.autoplay,d.loopTrack].some(v => typeof v !== "boolean")) return;
      playGen = d.playGen;
      pending = { ...d };
      ready = autoplayBlocked = false;
      errorCode = null;
      start();
      return;
    }
    if (d.playGen !== playGen) return;
    if (d.cmd === "close" && shape()) return close();
    if (!ready) {
      if (["play","pause","stop"].includes(d.cmd) && shape()) pending.autoplay = d.cmd === "play" && !document.hidden;
      if (d.cmd === "volume" && shape("value") && Number.isInteger(d.value) && number(d.value,100)) pending.volume = d.value;
      if (d.cmd === "mute" && shape("value") && typeof d.value === "boolean") pending.muted = d.value;
      return;
    }
    switch (d.cmd) {
      case "play": if (shape() && !document.hidden) player.playVideo(); break;
      case "pause": if (shape()) player.pauseVideo(); break;
      case "stop": if (shape()) player.stopVideo(); break;
      case "seek": if (shape("value") && number(d.value,86400)) player.seekTo(d.value,true); break;
      case "volume": if (shape("value") && Number.isInteger(d.value) && number(d.value,100)) player.setVolume(d.value); break;
      case "mute": if (shape("value") && typeof d.value === "boolean") d.value ? player.mute() : player.unMute(); break;
      default: return;
    }
    emit();
  }
  function start() {
    if (closed || !pending || !window.YT?.Player) return;
    const d = pending;
    player?.destroy();
    document.body.replaceChildren(Object.assign(document.createElement("div"),{ id:"player" }));
    const active = () => !closed && d.playGen === playGen;
    player = new YT.Player("player", {
      host:"https://www.youtube-nocookie.com", width:"100%", height:"100%", videoId:d.videoId,
      playerVars:{ origin:location.origin, start:d.startSeconds, playsinline:1, controls:0, disablekb:1, fs:0, rel:0, iv_load_policy:3, loop:+d.loopTrack, playlist:d.loopTrack ? d.videoId : undefined },
      events:{
        onReady() {
          if (!active()) return;
          ready = true;
          player.setVolume(d.volume);
          d.muted ? player.mute() : player.unMute();
          if (d.autoplay && !document.hidden) player.playVideo();
          emit();
        },
        onStateChange() { if (active()) emit(); },
        onError(e) { if (active()) { errorCode=e.data; emit(); } },
        onAutoplayBlocked() { if (active()) { autoplayBlocked=true; emit(); } }
      }
    });
  }
  if (native) {
    window.control = receive;
    receive(initial);
  } else {
    addEventListener("message", e => {
      if (e.origin === expectedParentOrigin && e.source === window.parent) receive(e.data);
    });
    fetch(location.pathname + "?watch",{cache:"no-store"}).then(close,close);
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden || closed) return;
    if (pending) pending.autoplay = false;
    if (ready) player.pauseVideo();
  });
  setInterval(() => { if (ready) emit(); },1000);
  window.onYouTubeIframeAPIReady = start;
  document.head.append(Object.assign(document.createElement("script"),{src:"https://www.youtube.com/iframe_api"}));
})();
