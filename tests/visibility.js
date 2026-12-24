(() => {
    const settings = {autoPauseEnabled:true, autoResumeEnabled:true};
    const window = {JellyfinEnhanced:{currentSettings:settings}};
    const idle = {paused:true};
    const player = {
        paused:false, isConnected:true, currentSrc:'movie', closest:()=>null,
        pause(){this.paused=true;}, async play(){this.paused=false;}
    };
    let listener;
    const document = {
        querySelectorAll:()=>[idle,player],
        addEventListener(name,fn){if(name==='visibilitychange') listener=fn;}
    };
    /* PACKED_EVENTS */
    function switchTab(hidden, paused) {
        document.hidden=hidden;
        listener();
        if(player.paused!==paused) throw Error('Unexpected playback state on tab switch');
    }
    switchTab(true,true);
    switchTab(false,false);
    player.pause();
    switchTab(true,true);
    switchTab(false,true);
    player.play();
    settings.autoPauseEnabled=false;
    switchTab(true,false);
    switchTab(false,false);
    settings.autoPauseEnabled=true;
    settings.autoResumeEnabled=false;
    switchTab(true,true);
    switchTab(false,true);
    settings.autoResumeEnabled=true;
    player.play();
    switchTab(true,true);
    player.currentSrc='next';
    switchTab(false,true);
    player.play();
    document.pictureInPictureElement=player;
    switchTab(true,false);
    switchTab(false,false);
})();
