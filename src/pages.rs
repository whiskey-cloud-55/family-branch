//! Minimal server-rendered pages. Every value from outside goes through `esc`.

use crate::{
    db::Account,
    immich::ImmichPerson,
    immich::Asset,
    journal::{self, EntryView},
    people::{self, PersonView, RelationshipRow},
    store,
    tree,
};
use std::collections::{HashMap, HashSet};

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const HEAD: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Family Branch</title><style>
*{box-sizing:border-box}body{margin:0;font:16px/1.55 system-ui,-apple-system,sans-serif;color:#1F2A24;background:#FAF9F5}
a{color:#1F4F85}a:hover{color:#1F5C42}h1{font-size:36px;font-weight:600;letter-spacing:-.01em;margin:0}h2{font-size:22px;font-weight:600;margin:0 0 12px}h3{font-size:18px;font-weight:600;margin:16px 0 8px}h4{font-size:15px;margin:16px 0 4px}
main{max-width:1240px;margin:0 auto;padding:40px 40px 72px}main.narrow{max-width:960px}
.subtitle{color:#4A5750;margin:4px 0 0}.muted{color:#4A5750;font-size:14px}.err{color:#B3261E;font-weight:500}
.notice{padding:12px 16px;border-radius:12px;background:#E1EEE6;color:#1F2A24}
.box{background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:24px 28px;margin-top:24px}
label{display:block;font-size:14px;font-weight:600;color:#4A5750}
input,select,textarea{font:inherit;font-weight:400;color:#1F2A24;width:100%;padding:10px 14px;margin:6px 0 14px;border:1px solid #C9D3CB;border-radius:10px;background:#fff}
button,.btn{font:inherit;font-size:16px;font-weight:600;cursor:pointer;display:inline-flex;align-items:center;justify-content:center;min-height:48px;padding:0 22px;border-radius:12px;border:0;background:#1F5C42;color:#fff;text-decoration:none}
.btn:hover{color:#fff}.btn.outline,button.outline{background:transparent;border:1.5px solid #2F6FB0;color:#1F4F85}
form.inline{display:inline;margin:0}form.inline button{min-height:34px;padding:0 12px;font-size:14px;border-radius:9px;background:transparent;border:1.5px solid #2F6FB0;color:#1F4F85}
table{border-collapse:collapse;width:100%}td,th{padding:10px 8px;border-bottom:1px solid #EDF1ED;text-align:left;vertical-align:top}
.tag,.chip{display:inline-block;font-size:13px;font-weight:600;padding:3px 12px;border-radius:14px;white-space:nowrap}.tag{background:#FBE3D2;color:#8A3E0C}.chip{background:#E1EEE6;color:#1F5C42;text-decoration:none;margin:0 6px 6px 0}.chip.blue{background:#DCE9F7;color:#1F4F85}
.t0{background:#CFE6DA;color:#1F5C42}.t1{background:#FBE3D2;color:#8A3E0C}.t2{background:#DCE9F7;color:#1F4F85}
.face{width:80px;height:80px;border-radius:50%;object-fit:cover;display:inline-flex;align-items:center;justify-content:center;font-size:26px;font-weight:600;vertical-align:middle;flex:none}.small-face{width:40px;height:40px;font-size:14px}.person-title .face{width:64px;height:64px;font-size:22px;margin-right:12px}
.faces{display:flex;flex-wrap:wrap;gap:12px}.facepick{margin:0}.facepick button{width:120px;min-height:0;padding:10px;display:flex;flex-direction:column;align-items:center;gap:4px;background:#fff;border:1px solid #DDE4DD;border-radius:12px;color:#1F2A24;font-size:14px;font-weight:600}.facepick button:hover{border-color:#2F6FB0}.facepick img{width:72px;height:72px;border-radius:50%;object-fit:cover;background:#EDF1ED}.rel{font-size:12px;color:#4A5750;font-weight:500}
details.add{margin:12px 0}details.add summary{cursor:pointer;color:#1F5C42;font-weight:600}details.add form{margin-top:12px;max-width:520px}
header.top{display:flex;align-items:center;gap:32px;flex-wrap:wrap;padding:16px 40px;min-height:72px;background:#FAF9F5;border-bottom:1px solid #DDE4DD}
.brand{display:flex;align-items:center;gap:12px;text-decoration:none;color:#1F2A24;font-size:20px;font-weight:600}.brand:hover{color:#1F2A24}
nav.main{display:flex;gap:4px;flex-wrap:wrap}nav.main a{padding:10px 16px;border-radius:20px;text-decoration:none;font-weight:500;color:#1F2A24}nav.main a.on{font-weight:600;color:#1F5C42;background:#E1EEE6}
.spacer{flex:1 1 0}form.search input{width:240px;height:40px;margin:0;padding:0 16px;border-radius:20px}
details.account{position:relative}details.account summary{list-style:none;cursor:pointer;border-radius:50%}details.account summary::-webkit-details-marker{display:none}
details.account summary:focus-visible{outline:2px solid #2F6FB0;outline-offset:2px}.avatar{width:40px;height:40px;border-radius:50%;object-fit:cover;background:#DCE9F7;color:#1F4F85;display:flex;align-items:center;justify-content:center;font-size:14px;font-weight:600}
.menu{position:absolute;right:0;top:50px;min-width:260px;background:#fff;border:1px solid #DDE4DD;border-radius:14px;box-shadow:0 8px 24px #1F2A2422;padding:6px 0;z-index:10}
.menu>*{display:block;margin:0;padding:8px 16px}.menu hr{padding:0;border:0;border-top:1px solid #EDF1ED;margin:6px 0}.menu a{color:#1F2A24;text-decoration:none}.menu a:hover,.menu button:hover{background:#F3F7F4}
.menu form{padding:0}.menu button{width:100%;min-height:0;padding:8px 16px;justify-content:flex-start;font-weight:500;background:none;border-radius:0;color:#1F2A24}
.tree-head{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:16px;margin-bottom:24px}
.legend{display:flex;align-items:center;gap:20px;flex-wrap:wrap;font-size:14px;color:#4A5750}.legend span.k{display:inline-flex;align-items:center;gap:6px}
.sw-sel{width:14px;height:14px;border-radius:4px;border:2px solid #2F6FB0}.sw-bd{width:14px;height:14px;border-radius:7px;background:#E07A2F}
.toggle{display:flex;gap:4px;padding:4px;border-radius:12px;background:#EDF1ED}.toggle a{min-height:40px;display:flex;align-items:center;padding:0 16px;border-radius:9px;color:#1F2A24;text-decoration:none;font-size:15px;font-weight:500}.toggle a.on{background:#fff;color:#1F5C42;font-weight:600}
.tree-row{display:flex;flex-wrap:wrap;gap:24px;align-items:flex-start}.tree-wrap{flex:1 1 600px;min-width:0;overflow-x:auto;background:#F3F7F4;border:1px solid #DDE4DD;border-radius:16px}
.canvas{position:relative}.ln{position:absolute;background:#B9C8BE}
.tcard{position:absolute;width:168px;height:68px;padding:0 12px;display:flex;align-items:center;gap:10px;background:#fff;border:1px solid #C9D3CB;border-radius:12px;text-decoration:none;color:#1F2A24}.tcard:hover{color:#1F2A24;border-color:#2F6FB0}.tcard.sel{border:2px solid #2F6FB0}
.tcard .av{flex:0 0 40px;width:40px;height:40px;border-radius:20px;display:flex;align-items:center;justify-content:center;font-size:14px;font-weight:600;object-fit:cover}
.tcard .nm{display:flex;flex-direction:column;min-width:0}.tcard .nm b{font-size:14px;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.tcard .nm span{font-size:12px;color:#4A5750;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.bday{position:absolute;padding:3px 10px;border-radius:12px;background:#FBE3D2;color:#8A3E0C;font-size:12px;font-weight:600}
.loose{display:flex;flex-wrap:wrap;gap:12px}.loose .tcard{position:static}
.panel{flex:1 1 288px;max-width:320px;min-width:260px;background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:24px;display:flex;flex-direction:column;gap:16px}
.btn.orange{background:#E07A2F;color:#1F2A24}.btn.orange:hover{color:#1F2A24;background:#EE8E46}.btn.small{min-height:36px;padding:0 14px;font-size:14px;border-radius:9px}
.jrow{display:flex;flex-wrap:wrap;gap:24px;align-items:flex-start}
.cal{flex:1 1 400px;max-width:520px;background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:20px 20px 12px}
.cal-head{display:flex;align-items:center;justify-content:space-between;gap:8px;margin-bottom:8px}.cal-head h2{margin:0;font-size:20px}
.cal-head a{display:flex;align-items:center;justify-content:center;width:40px;height:40px;border-radius:20px;text-decoration:none;font-size:20px;color:#1F2A24}.cal-head a:hover{background:#EDF1ED}
.cal table{table-layout:fixed}.cal th{font-size:12px;font-weight:600;color:#4A5750;text-align:center;padding:4px 0;border:0}.cal td{padding:3px;border:0}
.day{display:flex;flex-direction:column;justify-content:space-between;aspect-ratio:1;border-radius:10px;padding:5px 7px;text-decoration:none;color:#1F2A24;background:#F3F7F4 center/cover no-repeat;font-size:14px;font-weight:500}
.day:hover{color:#1F2A24;box-shadow:inset 0 0 0 2px #2F6FB0}.day.has{background-color:#FBE3D2}.day.photo{color:#fff;text-shadow:0 1px 3px #000a}.day.photo:hover{color:#fff}
.day.today .n{display:inline-flex;align-items:center;justify-content:center;width:24px;height:24px;margin:-2px 0 0 -4px;border-radius:12px;background:#1F5C42;color:#fff;text-shadow:none}
.day.sel{box-shadow:inset 0 0 0 3px #2F6FB0}.day.future{background:transparent;color:#B9C8BE;cursor:default}.day.future:hover{box-shadow:none}.day .cnt{align-self:flex-end;font-size:11px;font-weight:600;line-height:18px;background:#E07A2F;color:#fff;border-radius:9px;padding:0 6px;text-shadow:none}
.month-list{list-style:none;margin:12px 0 0;padding:12px 0 0;border-top:1px solid #EDF1ED;font-size:14px}.month-list li{padding:3px 0}.month-list .when{margin-right:8px}
.dayview{flex:999 1 520px;min-width:0;background:#fff;border:1px solid #DDE4DD;border-radius:20px;padding:32px 36px;display:flex;flex-direction:column;gap:8px}
.dayview .dh{display:flex;flex-wrap:wrap;align-items:flex-end;justify-content:space-between;gap:12px}.dayview .dh h2{font-size:32px;margin:0;letter-spacing:-.01em}
.entry{border-top:1px solid #EDF1ED;padding-top:20px;margin-top:16px;display:flex;flex-direction:column;gap:12px}.entry h3{font-size:24px;margin:0}
.when{font-size:14px;font-weight:600;color:#8A3E0C}
.who-chip{display:inline-flex;align-items:center;gap:8px;padding:4px 14px 4px 4px;border-radius:20px;background:#DCE9F7;color:#1F4F85;font-size:14px;font-weight:600;text-decoration:none;align-self:flex-start}.who-chip .face{width:32px;height:32px;font-size:12px}
.story p{margin:0 0 12px;font-size:17px;line-height:1.7;max-width:680px}
.photos{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:8px}.photos img{width:100%;aspect-ratio:1;object-fit:cover;border-radius:10px;background:#EDF1ED;display:block}
.pick{display:grid;grid-template-columns:repeat(auto-fill,minmax(120px,1fr));gap:8px;margin:8px 0 16px}.pick label{position:relative;margin:0;cursor:pointer}
.pick input{position:absolute;top:8px;left:8px;width:22px;height:22px;margin:0}.pick img{width:100%;aspect-ratio:1;object-fit:cover;border-radius:10px;border:3px solid transparent;display:block;background:#EDF1ED}.pick input:checked+img{border-color:#2F6FB0}
.pick .vid{position:absolute;bottom:8px;right:8px;font-size:11px;background:#1F2A24cc;color:#fff;padding:1px 6px;border-radius:6px}
.filter{display:flex;align-items:center;gap:8px}.filter select{width:auto;margin:0}
.jlist{list-style:none;margin:0;padding:0}.jlist li{padding:8px 0;border-bottom:1px solid #EDF1ED}
.me{display:flex;flex-wrap:wrap;align-items:center;gap:32px;background:#fff;border:1px solid #DDE4DD;border-radius:20px;padding:32px 36px}.me-face{flex:none}.me .me-photo{width:112px;height:112px;font-size:38px;margin:0}
.me .who{flex:1 1 320px;min-width:0;display:flex;flex-direction:column;gap:10px;align-items:flex-start}.me h1{font-size:44px;line-height:1.1;letter-spacing:-.02em}.me .lead{margin:0;font-size:18px;line-height:1.6;color:#4A5750;max-width:560px}.me .ctas{display:flex;flex-wrap:wrap;gap:12px;margin-top:6px}
.eyebrow{padding:6px 14px;border-radius:16px;background:#DCE9F7;color:#1F4F85;font-size:14px;font-weight:600}
.ways{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:24px}.way{background:#fff;border:1px solid #DDE4DD;border-radius:16px;padding:28px;display:flex;flex-direction:column;gap:12px;align-items:flex-start}
.way h3{margin:0;font-size:22px}.way p{margin:0;font-size:16px;line-height:1.6;color:#4A5750}.way a.go{font-weight:600;text-decoration:none;margin-top:auto}
.way .ico{display:flex;align-items:center;justify-content:center;width:48px;height:48px;border-radius:24px}
.home-cols{display:flex;flex-wrap:wrap;gap:24px;margin-top:40px}.home-cols .box{flex:1 1 440px;min-width:0;margin-top:0}
.box-head{display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:8px}.box-head h2{margin:0}
.hrow{display:flex;align-items:center;gap:14px;padding:12px 0;border-top:1px solid #EDF1ED}.hrow .face{width:44px;height:44px;font-size:14px;margin:0}.hrow .grow{flex:1 1 0;min-width:0}.hrow .grow b{display:block;font-weight:600}
.hrow .grow a{font-weight:600}.hrow .btn.small{flex:none}.hrow .when{flex:0 0 64px;text-align:center;padding:6px 0;border-radius:12px;background:#FBE3D2;color:#8A3E0C;font-size:14px}
.empty{display:flex;flex-direction:column;align-items:center;text-align:center;gap:10px;padding:32px 24px;border:1.5px dashed #C9D3CB;border-radius:16px;background:#FAF9F5}
.empty .ico{display:flex;align-items:center;justify-content:center;width:56px;height:56px;border-radius:28px;margin-bottom:4px}.empty h3{margin:0;font-size:20px}.empty p{margin:0;color:#4A5750;max-width:460px}
.empty .ctas{display:flex;flex-wrap:wrap;gap:12px;justify-content:center;margin-top:8px}.empty form{margin:0}
.empty.slim{flex-direction:row;text-align:left;align-items:flex-start;padding:16px 18px;gap:14px;margin:8px 0}.empty.slim .ico{width:40px;height:40px;margin:0;flex:none}.empty.slim h3{font-size:16px}.empty.slim p{font-size:14px}.empty.slim .ctas{justify-content:flex-start;margin-top:4px}
.kinds{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px}.kind{display:flex;flex-direction:column;gap:2px;padding:14px 16px;border:1.5px solid #DDE4DD;border-radius:14px;background:#fff;color:#1F2A24;text-decoration:none}.kind b{font-size:16px;font-weight:600}.kind span{font-size:13px;color:#4A5750}.kind:hover{color:#1F2A24;border-color:#2F6FB0}.kind.on{border-color:#2F6FB0;background:#DCE9F7}.kind.on b{color:#1F4F85}
.step-n{display:inline-flex;align-items:center;justify-content:center;width:28px;height:28px;margin-right:10px;border-radius:14px;background:#1F5C42;color:#fff;font-size:14px;font-weight:600;vertical-align:2px}
form.search-in input{margin:0 0 8px;border-radius:20px}form.hrow{margin:0}form.hrow b{font-weight:600}
.rrow{display:flex;align-items:center;gap:14px;margin:0;padding:12px 4px;border-top:1px solid #EDF1ED;font-size:inherit;font-weight:inherit;color:inherit;cursor:pointer}.rrow:first-child{border-top:0}.rrow[hidden]{display:none}.rrow:hover{background:#F3F7F4}
.rrow input{width:22px;height:22px;margin:0;padding:0;flex:none}.rrow .small-face{margin:0}.rrow .grow{flex:1 1 0;min-width:0}.rrow b{font-weight:600}
.review-tools{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin-bottom:8px}.review-tools[hidden]{display:none}.review-tools input{flex:1 1 200px;width:auto;margin:0;border-radius:20px}
.review-bar{position:sticky;bottom:0;display:flex;flex-wrap:wrap;gap:12px;padding:16px 0 4px;margin-top:8px;background:#fff;border-top:1px solid #EDF1ED}
.tiles{display:flex;gap:16px;margin:16px 0}.tile{flex:1 1 0;display:flex;flex-direction:column;padding:18px 22px;background:#fff;border:1px solid #DDE4DD;border-radius:16px}.tile b{font-size:36px;line-height:1.1;font-weight:600}.tile span{color:#4A5750}
.subnav{display:flex;gap:4px;margin:0 0 16px;padding-bottom:12px;border-bottom:1px solid #DDE4DD}.subnav a{padding:8px 18px;border:1.5px solid #C9D3CB;border-radius:20px;background:#fff;text-decoration:none;font-weight:600;color:#1F5C42}.subnav a:hover{background:#EDF1ED;color:#1F2A24}.subnav a.on{font-weight:600;color:#1F5C42;background:#E1EEE6}
label.check{display:flex;align-items:center;gap:10px;font-size:16px;font-weight:500;color:#1F2A24;margin:10px 0}label.check input{width:20px;height:20px;margin:0}
.group{border-top:1px solid #EDF1ED;padding-top:16px;margin-top:16px}.group:first-of-type{border-top:0;margin-top:0;padding-top:0}.group h3{margin:0 0 8px;display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.members{list-style:none;margin:0 0 12px;padding:0}.members li{display:flex;flex-wrap:wrap;align-items:center;gap:8px 12px;padding:8px 0;border-bottom:1px solid #EDF1ED}.members li .grow{flex:1 1 200px}
.secret{font-family:ui-monospace,monospace;font-size:14px;word-break:break-all;background:#F2F5F2;padding:12px 14px;border-radius:10px}
.photos .ph{position:relative;display:block}.photos .ph .play{position:absolute;right:8px;bottom:8px;width:28px;height:28px;border-radius:14px;background:rgba(31,42,36,.7);color:#fff;font-size:12px;line-height:28px;text-align:center}
h2.month{margin:28px 0 12px;font-size:18px}.more{text-align:center;margin:24px 0}
.panel .who{display:flex;align-items:center;gap:14px}.panel .who .face{width:64px;height:64px;font-size:22px}.panel h2{margin:0}.panel .grp{display:flex;flex-direction:column;gap:6px}.panel .grp>span{font-size:13px;font-weight:600;color:#4A5750}.panel .first{padding-top:12px;border-top:1px solid #EDF1ED}
@media (max-width:720px){
body{padding-bottom:calc(72px + env(safe-area-inset-bottom))}
main,main.narrow{padding:20px 16px 32px}h1{font-size:28px}h2{font-size:20px}
.box{padding:18px 16px;margin-top:16px;border-radius:14px}td,th{overflow-wrap:anywhere}
input,select,textarea{padding:12px 14px}
header.top{gap:12px;padding:10px 16px;min-height:0}
.brand{font-size:18px}.spacer{flex:1 1 0}
form.search{order:5;flex:1 0 100%}form.search input{width:100%;height:44px}
nav.main{position:fixed;left:0;right:0;bottom:0;z-index:20;display:grid;grid-template-columns:repeat(2,1fr);gap:0;padding:6px 8px calc(6px + env(safe-area-inset-bottom));background:#FAF9F5;border-top:1px solid #DDE4DD}
nav.main a[href="/people"]{display:none}nav.main a{text-align:center;padding:12px 0;border-radius:14px;font-size:15px}
.menu{min-width:0;width:min(280px,calc(100vw - 32px))}.menu a,.menu button{padding:12px 16px}
form.inline button{min-height:44px;white-space:nowrap}.btn.small{min-height:44px}
.tree-head{flex-direction:column;align-items:stretch;gap:12px}.toggle{width:100%}.toggle a{flex:1;justify-content:center;padding:0 6px;font-size:14px;white-space:nowrap}.legend{gap:12px}
.tree-row{gap:16px}.tree-wrap{flex:1 1 100%;-webkit-overflow-scrolling:touch}
.panel{flex:1 1 100%;max-width:none;min-width:0;padding:18px 16px}
.jrow{gap:16px}.cal{flex:1 1 100%;max-width:none;min-width:0;padding:14px 10px 8px}
.cal td{padding:2px}.day{padding:3px 4px;font-size:13px;border-radius:8px}.day .cnt{font-size:10px;padding:0 5px}
.dayview{flex:1 1 100%;padding:20px 16px;border-radius:16px}.dayview .dh h2{font-size:24px}.entry h3{font-size:20px}
.story p{font-size:16px}
.photos{grid-template-columns:repeat(auto-fill,minmax(100px,1fr))}.pick{grid-template-columns:repeat(auto-fill,minmax(96px,1fr))}
.faces{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}.facepick button{width:100%;padding:10px 4px}
#details table,#details tbody,section[id^="p-"] table,section[id^="p-"] tbody{display:block}
#details tr,section[id^="p-"] tr{display:flex;flex-wrap:wrap;align-items:center;gap:2px 12px;padding:10px 0;border-bottom:1px solid #EDF1ED}
#details td,section[id^="p-"] td{padding:0;border:0}
#details td:first-child,section[id^="p-"] td:first-child{flex:1 1 0;font-weight:600;color:#4A5750;font-size:14px}
#details td:nth-child(2),section[id^="p-"] td:nth-child(2){order:3;flex:1 1 100%}
.me{padding:20px 16px;gap:16px;border-radius:16px}.me .me-photo{width:72px;height:72px;font-size:26px}.me h1{font-size:30px}.me .lead{font-size:16px}.me .ctas{width:100%}.me .ctas .btn{flex:1 1 100%}
.ways{grid-template-columns:1fr;gap:16px}.way{padding:20px}.home-cols{margin-top:24px;gap:16px}.home-cols .box{flex-basis:100%}
.kinds{grid-template-columns:repeat(2,minmax(0,1fr))}.tile{padding:14px 16px}.tile b{font-size:30px}.review-bar{bottom:72px;padding-bottom:12px}.review-bar>button{flex:1 1 auto}.kind{padding:12px 14px}
.empty{padding:24px 16px}.empty .ctas{flex-direction:column;align-self:stretch}.empty .ctas .btn,.empty .ctas button{width:100%}.empty.slim{padding:14px}.empty.slim .ctas{flex-direction:row;align-self:flex-start}.empty.slim .ctas .btn,.empty.slim .ctas button{width:auto}
.person-title{flex-wrap:wrap}.person-title .face{width:52px;height:52px;font-size:18px}
details.add form{max-width:none}
}
</style></head><body>"#;

/// Closes the account menu on an outside click or Escape. The menu works without it.
const MENU_SCRIPT: &str = r#"<script>
document.addEventListener('click',function(e){document.querySelectorAll('details.account[open]').forEach(function(d){if(!d.contains(e.target))d.removeAttribute('open')})});
document.addEventListener('keydown',function(e){if(e.key==='Escape')document.querySelectorAll('details.account[open]').forEach(function(d){d.removeAttribute('open');d.querySelector('summary').focus()})});
</script>"#;

const LOGO: &str = r##"<svg viewBox="0 0 200 200" width="40" height="40" aria-hidden="true"><rect width="200" height="200" rx="44" fill="#2F7D5B"/><path d="M58 100 C 76 48, 150 48, 192 100 C 150 152, 76 152, 58 100 Z" fill="#FAF9F5"/><path d="M18 68 C 44 68, 52 92, 70 97" fill="none" stroke="#FAF9F5" stroke-width="9" stroke-linecap="round"/><path d="M18 132 C 44 132, 52 108, 70 103" fill="none" stroke="#FAF9F5" stroke-width="9" stroke-linecap="round"/><text x="78" y="120" font-size="78" font-weight="700" font-family="system-ui, -apple-system, sans-serif" fill="#174A35">ch</text></svg>"##;

/// What the account menu shows for the signed-in user.
pub struct AccountMenu<'a> {
    pub account: &'a Account,
    pub connected: bool,
    /// The user's own Immich face, if they've linked themselves.
    pub face: Option<String>,
}

/// The top bar. `active`: "home" (your tree), "people", "shared" or "" (none).
/// Journals live on each person's page; "Shared" is what others share with you.
fn top(menu: Option<&AccountMenu>, active: &str) -> String {
    let brand = format!(r#"<a class="brand" href="/">{LOGO}<span>Family Branch</span></a>"#);
    let Some(m) = menu else {
        return format!(r#"<header class="top">{brand}</header>"#);
    };
    let avatar = match &m.face {
        Some(iid) => format!(r#"<img class="avatar" src="/immich/people/{}/thumbnail" alt="">"#, esc(iid)),
        None => format!(r#"<span class="avatar">{}</span>"#, esc(&initials(&m.account.name))),
    };
    let on = |name: &str| if active == name { r#" class="on" aria-current="page""# } else { "" };
    let status = if m.connected { "Connected to Immich" } else { "Not connected to Immich" };
    format!(
        r#"<header class="top">{brand}
<nav class="main"><a href="/"{home}>Home</a><a href="/people"{people}>People</a><a href="/shared"{shared}>Shared</a></nav>
<span class="spacer"></span>
<form class="search" method="get" action="/people" role="search"><input type="search" name="q" aria-label="Search people" placeholder="Search people"></form>
<details class="account"><summary aria-label="Account menu for {name}" title="{name}">{avatar}</summary>
<div class="menu">
<p><strong>{name}</strong><br><span class="muted">{email}</span></p>
<p class="muted">{status}</p>
<hr>
<form method="post" action="/logout"><button type="submit">Sign out</button></form>
<a href="/groups">Groups…</a>
<a href="/calendar">Birthday calendars…</a>
<a href="/disconnect">Disconnect from Immich…</a>
</div></details></header>{script}"#,
        home = on("home"),
        people = on("people"),
        shared = on("shared"),
        name = esc(&m.account.name),
        email = esc(&m.account.email),
        script = MENU_SCRIPT,
    )
}

const FOOT: &str = "</main></body></html>";

/// A page in the usual frame (top bar, then `body` inside `<main>`), for pages
/// built outside this file (e.g. `calendar_web`). `body` must already be escaped.
pub fn shell(menu: &AccountMenu, active: &str, narrow: bool, body: &str) -> String {
    format!(
        r#"{HEAD}{top}<main{class}>{body}{FOOT}"#,
        top = top(Some(menu), active),
        class = if narrow { r#" class="narrow""# } else { "" },
    )
}

/// A page with only the brand bar (no account menu), for someone who opened a
/// private link without signing in. `body` must already be escaped.
pub fn bare(body: &str) -> String {
    format!(r#"{HEAD}{top}<main class="narrow">{body}{FOOT}"#, top = top(None, ""))
}

/// A story someone shared: the day, who it's about and who shared it, then the
/// story and its photos. Photo `src`s are `{photo_base}/<asset id>`.
pub fn shared_entry(e: &EntryView, from: &str, photo_base: &str) -> String {
    let photos: String = e
        .doc
        .photos
        .iter()
        .map(|id| {
            format!(
                r#"<a href="{b}/{id}?size=preview" target="_blank" rel="noopener noreferrer"><img src="{b}/{id}" alt="" loading="lazy"></a>"#,
                b = esc(photo_base),
                id = esc(id),
            )
        })
        .collect();
    format!(
        r#"<article class="entry" id="e-{id}"><span class="when">{wday}, {long}</span><h3>{title}</h3><p class="muted">About {about} · shared by {from}</p><div class="story">{story}</div>{photos}</article>"#,
        id = esc(&e.id),
        wday = journal::weekday_name(&e.doc.date),
        long = esc(&journal::long_date(&e.doc.date)),
        title = esc(&entry_title(e)),
        about = esc(&e.person_name),
        from = esc(from),
        story = story_html(&e.doc.story),
        photos = if photos.is_empty() { String::new() } else { format!(r#"<div class="photos">{photos}</div>"#) },
    )
}

fn error_block(error: Option<&str>) -> String {
    error
        .map(|e| format!(r#"<p class="err" role="alert">{}</p>"#, esc(e)))
        .unwrap_or_default()
}

pub fn login(error: Option<&str>, email: &str) -> String {
    format!(
        r#"{head}{top}<main class="narrow"><div class="box" style="max-width:520px">
<h1>Sign in</h1><p class="subtitle">Use your Immich account.</p>{err}
<form method="post" action="/login" style="margin-top:20px">
<label>Email<input name="email" type="email" autocomplete="username" required value="{email}"></label>
<label>Password<input name="password" type="password" autocomplete="current-password" required></label>
<button type="submit">Sign in</button>
</form>
<p class="muted">The first time you sign in, Family Branch creates its own read-only key in Immich, named “Family Branch”. Your password is used once to do that and is never stored. You can revoke the key at any time in Immich under Account Settings → API Keys.</p>
</div>{foot}"#,
        head = HEAD,
        top = top(None, ""),
        err = error_block(error),
        email = esc(email),
        foot = FOOT,
    )
}

/// Confirm disconnecting: needs the Immich password, so it's a page, not a menu item.
pub fn disconnect(menu: &AccountMenu, error: Option<&str>) -> String {
    format!(
        r#"{head}{top}<main class="narrow"><div class="box" style="max-width:560px">
<h1>Disconnect from Immich</h1>{err}
<p>This revokes Family Branch's read-only key in Immich, deletes it here, signs you out on every device, and turns off your birthday calendar links and the private links you gave relatives. Your people and tree stay; sign in again to reconnect.</p>
<form method="post" action="/disconnect">
<label>Immich password<input name="password" type="password" autocomplete="current-password" required autofocus></label>
<button type="submit">Disconnect</button> <a class="btn outline" href="/">Cancel</a>
</form></div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), ""),
        err = error_block(error),
        foot = FOOT,
    )
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// Green, orange or blue initials, steady per person.
fn tint(id: &str) -> &'static str {
    let n: u32 = id.bytes().map(u32::from).sum();
    ["t0", "t1", "t2"][(n % 3) as usize]
}

/// A round face: the linked Immich thumbnail, or initials.
fn face(person: &PersonView, class: &str) -> String {
    face_in(person, class, None)
}

/// Where a linked face's picture comes from: the owner's own proxy, or the
/// shared tree's (keyed by person, so a visitor never sees Immich ids).
fn face_src(p: &PersonView, sh: Option<&SharedTree>) -> Option<String> {
    let iid = p.immich_person_id.as_deref()?;
    Some(match sh {
        Some(sh) => format!("{}/faces/{}", sh.base, p.id),
        None => format!("/immich/people/{iid}/thumbnail"),
    })
}

fn face_in(person: &PersonView, class: &str, sh: Option<&SharedTree>) -> String {
    match face_src(person, sh) {
        Some(src) => format!(
            r#"<img class="{class}" src="{src}" alt="" loading="lazy">"#,
            class = class,
            src = esc(&src),
        ),
        None => format!(
            r#"<span class="{class} {tint}" aria-hidden="true">{}</span>"#,
            esc(&initials(&person.display_name)),
            class = class,
            tint = tint(&person.id),
        ),
    }
}

fn field_value<'a>(p: &'a PersonView, kind: &str) -> Option<&'a str> {
    p.fields.iter().find(|f| f.kind == kind).map(|f| f.value.as_str())
}

/// "1941 to 2016", "Born 1944", "Died 2016", or None.
fn lifespan(p: &PersonView) -> Option<String> {
    let born = field_value(p, "birthday").and_then(tree::year);
    let died = field_value(p, "death").and_then(tree::year);
    match (born, died) {
        (Some(b), Some(d)) => Some(format!("{b} to {d}")),
        (Some(b), None) => Some(format!("Born {b}")),
        (None, Some(d)) => Some(format!("Died {d}")),
        (None, None) => None,
    }
}

/// "Dec 18" if a living person's birthday is within the next 60 days.
fn birthday_soon(p: &PersonView, today: (i64, u32, u32)) -> Option<String> {
    if field_value(p, "death").is_some() {
        return None;
    }
    let (m, d) = tree::month_day(field_value(p, "birthday")?)?;
    (tree::days_until(today, (m, d)) <= 60).then(|| format!("{} {d}", tree::month_name(m)))
}

fn tree_card(p: &PersonView, relation: &str, href: &str, selected: bool, style: &str, sh: Option<&SharedTree>) -> String {
    let av = match face_src(p, sh) {
        Some(src) => format!(r#"<img class="av" src="{}" alt="" loading="lazy">"#, esc(&src)),
        None => format!(r#"<span class="av {}">{}</span>"#, tint(&p.id), esc(&initials(&p.display_name))),
    };
    let sub = lifespan(p).unwrap_or_else(|| relation.to_string());
    format!(
        r#"<a class="tcard{sel}" href="{href}" style="{style}"{cur}>{av}<span class="nm"><b>{name}</b><span>{sub}</span></span></a>"#,
        sel = if selected { " sel" } else { "" },
        cur = if selected { r#" aria-current="true""# } else { "" },
        href = esc(href),
        name = esc(&p.display_name),
        sub = esc(&sub),
    )
}

fn name_chips(ids: &[String], by_id: &HashMap<String, &PersonView>, gens: usize, tree_href: &str) -> String {
    ids.iter()
        .filter_map(|id| by_id.get(id))
        .map(|p| format!(r#"<a class="chip" href="{}?p={}&amp;g={gens}">{}</a>"#, esc(tree_href), esc(&p.id), esc(&p.display_name)))
        .collect()
}

/// Someone else's tree, opened from Shared or a private link.
pub struct SharedTree<'a> {
    /// Where its pages live: "/shared/<owner>" for a signed-in member, "/s/<token>" for a link.
    pub base: &'a str,
    /// The sharer's name.
    pub from: &'a str,
}

pub struct TreeView<'a> {
    pub tree: &'a tree::Tree,
    pub layout: &'a tree::Layout,
    pub by_id: &'a HashMap<String, &'a PersonView>,
    pub rels: &'a [RelationshipRow],
    pub selected: String,
    /// Generations asked for (2, 3 or 4).
    pub gens: usize,
    /// Set when a family member is looking at someone else's tree.
    pub shared: Option<SharedTree<'a>>,
    /// Set on Home (the signed-in person's own tree): "Around you" goes below the tree.
    pub home: Option<&'a HomeView<'a>>,
}

/// Which colour an empty state's icon sits on.
#[derive(Clone, Copy)]
enum Tone {
    Green,
    Blue,
    Orange,
}

/// An empty state: a dashed card with an icon, a title, one line of help and optional buttons.
/// `slim` is the small left-aligned form for use inside a card. `title`, `body` and `ctas` are
/// HTML: escape anything from outside before passing it in.
/// Shown on Shared when nobody has shared a story with you yet.
pub fn nothing_shared() -> String {
    empty(
        false,
        Tone::Blue,
        "Nothing shared with you yet",
        "When family put you in one of their groups and share a story with it, it shows up here.",
        r#"<a class="btn small outline" href="/groups">Make your own group</a>"#,
    )
}

/// Shown on Groups before the first group exists.
pub fn no_groups() -> String {
    empty(
        true,
        Tone::Green,
        "No groups yet",
        "Make one above, add people to it, then tick it on a story to share that story with them.",
        r##"<a class="btn small" href="#new-group">Make a group</a>"##,
    )
}

fn empty(slim: bool, tone: Tone, title: &str, body: &str, ctas: &str) -> String {
    let (icon, bg) = match tone {
        Tone::Green => (ICON_TREE, "#E1EEE6"),
        Tone::Blue => (ICON_PERSON, "#DCE9F7"),
        Tone::Orange => (ICON_BOOK, "#FBE3D2"),
    };
    format!(
        r#"<div class="empty{slim}"><span class="ico" style="background:{bg}">{icon}</span><div><h3>{title}</h3><p>{body}</p>{ctas}</div></div>"#,
        slim = if slim { " slim" } else { "" },
        ctas = if ctas.is_empty() { String::new() } else { format!(r#"<div class="ctas">{ctas}</div>"#) },
    )
}

/// A named Immich face that no one is linked to, with the same name as a person who has no face yet.
pub struct FaceSuggestion<'a> {
    pub person: &'a PersonView,
    pub face: &'a ImmichPerson,
}

/// Faces to review: suggestions by exact (case-insensitive) name, plus how many other visible,
/// unlinked faces are left (unnamed ones, or names that match nobody).
pub fn face_suggestions<'a>(people: &'a [PersonView], faces: &'a [ImmichPerson]) -> (Vec<FaceSuggestion<'a>>, usize) {
    let linked: HashSet<&str> = people.iter().filter_map(|p| p.immich_person_id.as_deref()).collect();
    let mut taken: HashSet<&str> = HashSet::new();
    let mut suggestions = Vec::new();
    let mut open = 0;
    for f in faces.iter().filter(|f| !f.is_hidden && !linked.contains(f.id.as_str())) {
        let name = f.name.trim().to_lowercase();
        let hit = if name.is_empty() {
            None
        } else {
            people.iter().find(|p| {
                p.immich_person_id.is_none() && !taken.contains(p.id.as_str()) && p.display_name.trim().to_lowercase() == name
            })
        };
        match hit {
            Some(person) => {
                taken.insert(person.id.as_str());
                suggestions.push(FaceSuggestion { person, face: f });
            }
            None => open += 1,
        }
    }
    (suggestions, open)
}

/// A living person's next birthday.
pub struct Upcoming<'a> {
    pub person: &'a PersonView,
    pub month: u32,
    pub day: u32,
    /// Days from today (0 = today).
    pub days: i64,
    /// The age they turn, when the birth year is known.
    pub turning: Option<i64>,
}

/// Birthdays of living people within `within` days of `today`, soonest first.
pub fn upcoming_birthdays<'a>(people: &'a [PersonView], today: (i64, u32, u32), within: i64) -> Vec<Upcoming<'a>> {
    let now = tree::days_from_civil(today.0, today.1, today.2);
    let mut out: Vec<Upcoming> = people
        .iter()
        .filter(|p| field_value(p, "death").is_none())
        .filter_map(|p| {
            let raw = field_value(p, "birthday")?;
            let (month, day) = tree::month_day(raw)?;
            let days = tree::days_until(today, (month, day));
            if days > within {
                return None;
            }
            let next_year = tree::civil_from_days(now + days).0;
            let turning = tree::year(raw)
                .and_then(|y| y.parse::<i64>().ok())
                .map(|b| next_year - b)
                .filter(|t| *t > 0);
            Some(Upcoming { person: p, month, day, days, turning })
        })
        .collect();
    out.sort_by(|a, b| a.days.cmp(&b.days).then_with(|| a.person.display_name.cmp(&b.person.display_name)));
    out
}

/// How many relatives and stories Home lists.
const HOME_FAMILY: usize = 8;
const HOME_STORIES: usize = 3;

/// `me`'s parents, partner(s), children and siblings, in that order, each with the word for how
/// they relate to `me`. Names sort within a group.
pub fn immediate_family<'a>(me: &str, people: &'a [PersonView], rels: &[RelationshipRow]) -> Vec<(&'static str, &'a PersonView)> {
    let mut groups: [Vec<&PersonView>; 4] = Default::default();
    for r in rels {
        let Some((other, how)) = r.from_side(me) else { continue };
        let Some(p) = people.iter().find(|p| p.id == other) else { continue };
        let slot = match how {
            people::Relation::ChildOf => 0,
            people::Relation::PartnerOf => 1,
            people::Relation::ParentOf => 2,
            people::Relation::SiblingOf => 3,
        };
        groups[slot].push(p);
    }
    let mut out = Vec::new();
    for (label, mut g) in ["Parent", "Partner", "Child", "Sibling"].into_iter().zip(groups) {
        g.sort_by(|a, b| a.display_name.cmp(&b.display_name).then_with(|| a.id.cmp(&b.id)));
        g.dedup_by(|a, b| a.id == b.id);
        out.extend(g.into_iter().map(|p| (label, p)));
    }
    out
}

/// What the home page shows.
pub struct HomeView<'a> {
    /// The person the account owner has claimed as themselves: Home is about them.
    pub me: &'a PersonView,
    pub family: Vec<(&'static str, &'a PersonView)>,
    /// Stories about `me`, newest first.
    pub recent: Vec<EntryView>,
    /// Today as `YYYY-MM-DD`.
    pub today: String,
    /// Whether anyone else is in the tree yet.
    pub others: bool,
    pub suggestions: Vec<FaceSuggestion<'a>>,
    /// Other visible Immich faces nobody is linked to yet.
    pub open_faces: usize,
    /// Set when Immich couldn't be asked.
    pub faces_error: Option<String>,
    pub upcoming: Vec<Upcoming<'a>>,
}

const ICON_TREE: &str = r##"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#1F5C42" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="5" r="2.5"/><circle cx="5" cy="19" r="2.5"/><circle cx="19" cy="19" r="2.5"/><path d="M12 7.5V13M12 13L5 16.5M12 13L19 16.5"/></svg>"##;
const ICON_PERSON: &str = r##"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#1F4F85" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="8" r="3.5"/><path d="M5 20c0-3.9 3.1-6.5 7-6.5s7 2.6 7 6.5"/></svg>"##;
const ICON_BOOK: &str = r##"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="#8A3E0C" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3V4z"/><path d="M9 9h6M9 13h6"/></svg>"##;

/// "Around you", below the tree on Home: the signed-in person's immediate family and recent
/// stories, then faces to review and birthdays coming up.
fn around_you(v: &HomeView) -> String {
    const SHOWN: usize = 5;
    let me = v.me;
    let mid = esc(&me.id);

    // Family.
    let mut family = String::new();
    for (label, p) in v.family.iter().take(HOME_FAMILY) {
        let sub = match lifespan(p) {
            Some(l) => format!("{label} · {l}"),
            None => (*label).to_string(),
        };
        family.push_str(&format!(
            r#"<div class="hrow">{face}<div class="grow"><a href="/people/{id}">{name}</a><span class="muted" style="display:block">{sub}</span></div></div>"#,
            face = face(p, "face"),
            id = esc(&p.id),
            name = esc(&p.display_name),
            sub = esc(&sub),
        ));
    }
    if v.family.len() > HOME_FAMILY {
        family.push_str(&format!(r##"<p class="muted"><a href="#tree">{} more in the tree</a></p>"##, v.family.len() - HOME_FAMILY));
    }
    if family.is_empty() {
        family = if v.others {
            empty(true, Tone::Green, "No relatives added yet", "Say how people are related to you and they show up here.", &format!(r##"<a class="btn small" href="/people/{mid}/relatives/new">Add a relative</a>"##))
        } else {
            empty(true, Tone::Green, "No one else yet", "Add the people in your family first, then connect them to you.", r##"<a class="btn small" href="/people#add-people">Add people</a>"##)
        };
    }

    // Recent stories.
    let mut stories = String::new();
    for e in v.recent.iter().take(HOME_STORIES) {
        let mut ymd = e.doc.date.splitn(3, '-').filter_map(|x| x.parse::<u32>().ok());
        let chip = match (ymd.next(), ymd.next(), ymd.next()) {
            (Some(_), Some(m), Some(d)) => format!("{} {d:02}", tree::month_name(m)),
            _ => String::new(),
        };
        stories.push_str(&format!(
            r#"<div class="hrow"><span class="when">{chip}</span><div class="grow"><a href="{href}">{title}</a><span class="muted" style="display:block">{long}</span></div></div>"#,
            href = esc(&format!("{}#e-{}", day_href(&e.doc.date, &me.id), e.id)),
            title = esc(&entry_title(e)),
            long = esc(&journal::long_date(&e.doc.date)),
        ));
    }
    let new_story = format!("/journal/new?d={}&amp;p={mid}", esc(&v.today));
    if stories.is_empty() {
        stories = empty(true, Tone::Orange, "No stories about you yet", "Write down a memory and it shows up here.", &format!(r#"<a class="btn small orange" href="{new_story}">Write one</a>"#));
    } else {
        stories.push_str(&format!(r#"<p class="muted"><a href="/people/{mid}/journal">All your stories</a></p>"#));
    }

    // Faces to review.
    let mut faces = String::new();
    for sug in v.suggestions.iter().take(SHOWN) {
        faces.push_str(&format!(
            r##"<div class="hrow"><img class="face" src="/immich/people/{fid}/thumbnail" alt="" loading="lazy"><div class="grow"><b>{name}</b><span class="muted">Same name as someone in your people</span></div><a class="btn small outline" href="/people/{pid}#immich" aria-label="Review the match for {name}">Review</a></div>"##,
            fid = esc(&sug.face.id),
            pid = esc(&sug.person.id),
            name = esc(&sug.person.display_name),
        ));
    }
    let more = v.suggestions.len().saturating_sub(SHOWN);
    if more > 0 {
        faces.push_str(&format!(r#"<p class="muted"><a href="/people">{more} more suggested {}</a></p>"#, if more == 1 { "match" } else { "matches" }));
    }
    if let Some(e) = &v.faces_error {
        faces.push_str(&format!(r#"<p class="muted">{}</p>"#, esc(e)));
    } else {
        if v.suggestions.is_empty() {
            faces.push_str(&empty(true, Tone::Blue, "No suggested matches", "A face shows up here when its name in Immich matches someone in your people who has no face yet.", ""));
        }
        if v.open_faces > 0 {
            faces.push_str(&format!(
                r#"<p class="muted">{} other {} in Immich {} linked to anyone yet. Open a person to link theirs.</p>"#,
                v.open_faces,
                if v.open_faces == 1 { "face" } else { "faces" },
                if v.open_faces == 1 { "isn't" } else { "aren't" },
            ));
        }
    }

    // Birthdays.
    let mut coming = String::new();
    for u in v.upcoming.iter().take(8) {
        let mut sub = String::from("Birthday");
        if let Some(t) = u.turning {
            sub.push_str(&format!(" · turns {t}"));
        }
        sub.push_str(match u.days {
            0 => " · today",
            1 => " · tomorrow",
            _ => "",
        });
        coming.push_str(&format!(
            r#"<div class="hrow"><span class="when">{} {:02}</span><div class="grow"><a href="/people/{}">{}</a><span class="muted" style="display:block">{}</span></div></div>"#,
            tree::month_name(u.month),
            u.day,
            esc(&u.person.id),
            esc(&u.person.display_name),
            esc(&sub),
        ));
    }
    if coming.is_empty() {
        coming.push_str(&empty(true, Tone::Orange, "No birthdays in the next 60 days", "Add a birthday on a person's page and it shows up here.", ""));
    }

    format!(
        r#"<section class="around" aria-labelledby="around"><h2 id="around" style="margin:40px 0 0">Around you</h2>
<div class="home-cols">
<section class="box"><div class="box-head"><h2>Your family</h2><span class="chip" style="margin:0">Closest relatives</span></div>{family}</section>
<section class="box"><div class="box-head"><h2>Recent stories</h2><span class="chip" style="margin:0;background:#FBE3D2;color:#8A3E0C">About you</span></div>{stories}</section>
</div>
<div class="home-cols">
<section class="box"><div class="box-head"><h2>Faces to review</h2><span class="chip blue" style="margin:0">From Immich</span></div>{faces}</section>
<section class="box"><div class="box-head"><h2>Coming up</h2><span class="chip" style="margin:0">Next 60 days</span></div>{coming}</section>
</div></section>"#
    )
}

/// The ways someone can be related to the person you're adding a relative for:
/// (form value, label, one line of help). The value is `people::Relation::parse`'s.
const RELATIVE_KINDS: [(&str, &str, &str); 4] = [
    ("parent", "Parent", "One of their parents"),
    ("partner", "Partner", "A spouse or life partner"),
    ("child", "Child", "One of their children"),
    ("sibling", "Sibling", "Shares a parent with them"),
];

/// How many people the "already in your tree" list shows before asking you to search.
pub const RELATIVE_CANDIDATES: usize = 12;

pub struct RelativeView<'a> {
    /// The person the relative is being added for.
    pub anchor: &'a PersonView,
    /// What the relative will be to `anchor`: "parent", "partner", "child" or "sibling".
    pub kind: Option<&'a str>,
    /// The search box.
    pub q: &'a str,
    /// People in the tree not yet linked to `anchor`, matching `q`, by name (at most
    /// `RELATIVE_CANDIDATES` of them).
    pub candidates: Vec<&'a PersonView>,
    /// How many matched before cutting the list.
    pub matched: usize,
    /// Plain-text confirmation of what was just added.
    pub added: Option<String>,
    pub notice: Option<&'a str>,
}

/// "Add a relative" for one person: pick how they're related, then pick someone in the tree or
/// type a new name. The relative is always the subject: "Who is Tim's parent?".
pub fn add_relative_page(menu: &AccountMenu, v: &RelativeView) -> String {
    let a = v.anchor;
    let aid = esc(&a.id);
    let aname = esc(&a.display_name);
    let kind = v.kind.and_then(|k| RELATIVE_KINDS.iter().find(|(val, _, _)| *val == k));

    let cards: String = RELATIVE_KINDS
        .iter()
        .map(|(val, label, help)| {
            let on = kind.is_some_and(|(k, _, _)| k == val);
            format!(
                r#"<a class="kind{on}" href="/people/{aid}/relatives/new?as={val}"{cur}><b>{label}</b><span>{help}</span></a>"#,
                on = if on { " on" } else { "" },
                cur = if on { r#" aria-current="true""# } else { "" },
            )
        })
        .collect();

    let notice = v.notice.map(|n| format!(r#"<p class="err" role="alert">{}</p>"#, esc(n))).unwrap_or_default();
    let added = v
        .added
        .as_ref()
        .map(|t| {
            format!(
                r#"<p class="notice" role="status">{} Add another below, or <a href="/people/{aid}">go back to {aname}</a> or <a href="/?p={aid}">see the tree</a>.</p>"#,
                esc(t)
            )
        })
        .unwrap_or_default();

    let step2 = match kind {
        None => String::new(),
        Some((val, label, _)) => {
            let lower = label.to_lowercase();
            let mut list = String::new();
            for p in &v.candidates {
                list.push_str(&format!(
                    r#"<form class="hrow" method="post" action="/people/{aid}/relatives"><input type="hidden" name="as" value="{val}"><input type="hidden" name="other" value="{pid}">{face}<div class="grow"><b>{name}</b><span class="muted">{sub}</span></div><button class="btn small outline" type="submit" aria-label="Choose {name} as {aname}'s {lower}">Choose</button></form>"#,
                    pid = esc(&p.id),
                    face = face(p, "face"),
                    name = esc(&p.display_name),
                    sub = esc(&lifespan(p).unwrap_or_default()),
                ));
            }
            if v.matched > v.candidates.len() {
                list.push_str(&format!(r#"<p class="muted">{} more. Search to narrow the list.</p>"#, v.matched - v.candidates.len()));
            }
            if list.is_empty() {
                list = if v.q.trim().is_empty() {
                    empty(true, Tone::Blue, "No one else to choose from", "Everyone in your tree is already linked to them. Add someone new below.", "")
                } else {
                    empty(true, Tone::Blue, &format!("No one matches “{}”", esc(v.q.trim())), "Check the spelling, or add them as someone new below.", "")
                };
            }
            format!(
                r#"<section class="box"><h2><span class="step-n">2</span>Who is {aname}'s {lower}?</h2>
<h3>Someone already in your tree</h3>
<form class="search-in" method="get" action="/people/{aid}/relatives/new" role="search"><input type="hidden" name="as" value="{val}"><input type="search" name="q" value="{q}" placeholder="Search your people" aria-label="Search your people"></form>
{list}
<h3>Someone new</h3>
<form method="post" action="/people/{aid}/relatives"><input type="hidden" name="as" value="{val}"><label>Name<input name="name" required maxlength="200" autocomplete="off" value="{q}"></label><button type="submit">Add as {aname}'s {lower}</button></form>
</section>"#,
                q = esc(v.q.trim()),
            )
        }
    };

    format!(
        r#"{head}{top}<main class="narrow"><p style="margin:0"><a href="/people/{aid}">← {aname}</a></p>
<h1 class="person-title" style="display:flex;align-items:center;margin-top:8px">{face} Add a relative</h1><p class="subtitle">for {aname}</p>
{added}{notice}
<section class="box"><h2><span class="step-n">1</span>How are they related to {aname}?</h2><div class="kinds">{cards}</div></section>
{step2}
{foot}"#,
        head = HEAD,
        top = top(Some(menu), ""),
        face = face(a, "face"),
        foot = FOOT,
    )
}

/// Photos loaded for one person's Photos page.
pub enum PhotosState {
    /// Not connected to Immich (no key, or no Immich address).
    NoImmich,
    /// This person isn't linked to a face yet.
    NotLinked,
    /// Immich couldn't be reached or refused.
    Failed,
    /// Newest first.
    Loaded(Vec<Asset>),
}

/// How many more photos "Show more" adds, and the most the page will ever load.
pub const PHOTOS_STEP: usize = 60;
pub const PHOTOS_MAX: usize = 960;

pub struct PhotosView<'a> {
    pub person: &'a PersonView,
    pub state: PhotosState,
    /// How many photos were asked for (a multiple of PHOTOS_STEP).
    pub asked: usize,
}

/// Every photo Immich has of one person, newest first, a month at a time.
pub fn photos_page(menu: &AccountMenu, v: &PhotosView) -> String {
    let p = v.person;
    let name = esc(&p.display_name);
    let me = p.is_self;
    let back = format!(r#"<p style="margin:0"><a href="/people/{id}">← {who}</a></p>"#, id = esc(&p.id), who = if me { "My profile".to_string() } else { name.clone() });
    let write = format!(r#"<a class="btn outline small" href="/journal/new?p={}">Write a story</a>"#, esc(&p.id));
    let (sub, body) = match &v.state {
        PhotosState::NoImmich => (
            String::new(),
            empty(false, Tone::Orange, "Not connected to Immich", "Sign in again to connect Family Branch to your photo library.", r#"<a class="btn small outline" href="/login">Sign in</a>"#),
        ),
        PhotosState::NotLinked => (
            String::new(),
            empty(
                false,
                Tone::Blue,
                &format!("Link {name}\u{2019}s face first"),
                "Photos come from the face Immich has recognised. Pick which face is theirs and their photos appear here.",
                &format!(r##"<a class="btn small" href="/people/{}#immich">Pick their face</a>"##, esc(&p.id)),
            ),
        ),
        PhotosState::Failed => (
            String::new(),
            empty(true, Tone::Orange, "Couldn\u{2019}t load photos", "Immich didn\u{2019}t answer. Try again in a moment.", &format!(r#"<a class="btn small outline" href="/people/{}/photos">Try again</a>"#, esc(&p.id))),
        ),
        PhotosState::Loaded(list) if list.is_empty() => (
            String::new(),
            empty(false, Tone::Green, "No photos yet", &format!("Immich hasn\u{2019}t found {name} in any photos. New ones show up here on their own."), ""),
        ),
        PhotosState::Loaded(list) => {
            let more = list.len() >= v.asked && v.asked < PHOTOS_MAX;
            let sub = if more {
                format!("The newest {} photos.", list.len())
            } else if list.len() == 1 {
                "1 photo.".to_string()
            } else {
                format!("{} photos.", list.len())
            };
            let mut out = String::new();
            let mut open: Option<String> = None;
            for a in list {
                let label = journal::Month::of(&format!("{}-01", a.local_date_time.get(..7).unwrap_or(""))).map(|m| m.name()).unwrap_or_else(|| "Undated".to_string());
                if open.as_deref() != Some(label.as_str()) {
                    if open.is_some() {
                        out.push_str("</div>");
                    }
                    out.push_str(&format!(r#"<h2 class="month">{}</h2><div class="photos">"#, esc(&label)));
                    open = Some(label);
                }
                let play = if a.kind == "VIDEO" { r#"<span class="play" aria-label="Video">▶</span>"# } else { "" };
                out.push_str(&format!(
                    r#"<a class="ph" href="/immich/assets/{id}/thumbnail?size=preview" target="_blank" rel="noopener">{img}{play}</a>"#,
                    id = esc(&a.id),
                    img = asset_img(&a.id),
                ));
            }
            if open.is_some() {
                out.push_str("</div>");
            }
            if more {
                out.push_str(&format!(
                    r#"<p class="more"><a class="btn outline" href="/people/{}/photos?n={}">Show more</a></p>"#,
                    esc(&p.id),
                    v.asked + PHOTOS_STEP
                ));
            }
            (sub, out)
        }
    };
    format!(
        r#"{head}{top}<main class="narrow">{back}
<h1 class="person-title" style="display:flex;align-items:center;margin-top:8px">{face} Photos of {name}</h1>
<p class="subtitle">{sub}</p><p>{write}</p>
{body}
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        face = face(p, "face"),
        sub = esc(&sub),
        foot = FOOT,
    )
}

/// Step 1 of importing contacts: how to export a vCard, and where to upload it.
pub fn import_page(menu: &AccountMenu, notice: Option<&str>) -> String {
    let notice = notice.map(|n| format!(r#"<p class="err" role="alert">{}</p>"#, esc(n))).unwrap_or_default();
    format!(
        r#"{head}{top}<main class="narrow"><p style="margin:0"><a href="/people">← People</a></p>
<h1 style="margin-top:8px">Import contacts</h1><p class="subtitle">Bring people in from your address book. You choose who comes in before anything is added.</p>
{notice}
<section class="box"><h2><span class="step-n">1</span>Export a vCard file</h2>
<p class="muted">A vCard (.vcf) is how address books share contacts. Export only the people who belong in your family: it keeps your tree tidy.</p>
<details class="add" open><summary>Contacts on a Mac</summary><p>Select the people (⌘-click for several), then choose File → Export → Export vCard…</p></details>
<details class="add"><summary>iCloud.com</summary><p>Open Contacts, select the people, open the gear menu at the bottom left and choose Export vCard.</p></details>
<details class="add"><summary>Google Contacts</summary><p>Select the people, click Export, and choose vCard (for iOS Contacts).</p></details>
</section>
<section class="box"><h2><span class="step-n">2</span>Choose the file</h2>
<form method="post" action="/people/import/preview" enctype="multipart/form-data">
<label>vCard file<input type="file" name="file" accept=".vcf,text/vcard,text/x-vcard" multiple required></label>
<button type="submit">Review contacts</button>
</form>
<p class="muted">Nothing is added yet: next you pick who to bring in. Photos aren't imported; faces come from Immich. Importing the same person again updates them instead of adding a duplicate, and details you typed in are kept.</p>
</section>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        foot = FOOT,
    )
}

/// Above this many contacts the review list starts unticked: an address book is mostly not family.
pub const IMPORT_TICKED_BY_DEFAULT: usize = 40;

pub struct ImportReview<'a> {
    /// Names the stashed upload in `POST /people/import/confirm`.
    pub token: &'a str,
    pub rows: &'a [people::ImportRow],
    pub notice: Option<&'a str>,
    /// Indices to tick; None ticks by default (everyone if the list is short, otherwise no one).
    pub ticked: Option<&'a HashSet<usize>>,
}

/// Step 3: every contact in the file with a tick box. Nothing has been added yet.
pub fn import_review(menu: &AccountMenu, v: &ImportReview) -> String {
    let importable: Vec<&people::ImportRow> = v.rows.iter().filter(|r| r.name.is_some()).collect();
    let nameless = v.rows.len() - importable.len();
    let updating = importable.iter().filter(|r| r.existing.is_some()).count();
    let fresh = importable.len() - updating;
    let default_on = importable.len() <= IMPORT_TICKED_BY_DEFAULT;
    let is_on = |r: &people::ImportRow| match v.ticked {
        Some(set) => set.contains(&r.index),
        None => default_on,
    };
    let count = importable.iter().filter(|r| is_on(r)).count();

    let mut rows = String::new();
    for r in &importable {
        let name = r.name.as_deref().unwrap_or_default();
        let status = match &r.existing {
            Some(_) => r#"<span class="chip blue" style="margin:0 0 0 8px">Updates existing</span>"#,
            None => r#"<span class="chip" style="margin:0 0 0 8px">New</span>"#,
        };
        let has = r
            .has
            .iter()
            .map(|k| match *k {
                "phone" => "Phone",
                "email" => "Email",
                "birthday" => "Birthday",
                _ => "Address",
            })
            .collect::<Vec<_>>()
            .join(" · ");
        rows.push_str(&format!(
            r#"<label class="rrow"><input type="checkbox" name="pick" value="{i}"{on}><span class="face small-face {tint}" aria-hidden="true">{init}</span><span class="grow"><b>{name}</b>{status}<span class="muted" style="display:block">{has}</span></span></label>"#,
            i = r.index,
            on = if is_on(r) { " checked" } else { "" },
            tint = tint(name),
            init = esc(&initials(name)),
            name = esc(name),
            has = if has.is_empty() { "Just a name".to_string() } else { esc(&has) },
        ));
    }
    let mut summary = format!(
        "{} {} found: {fresh} new, {updating} already in your tree.",
        importable.len(),
        if importable.len() == 1 { "contact" } else { "contacts" },
    );
    if nameless > 0 {
        summary.push_str(&format!(" {nameless} without a name can't be imported."));
    }
    let hint = if v.ticked.is_none() && !default_on {
        r#"<p class="notice">That's a lot of people. Tick the ones who belong in your family.</p>"#
    } else {
        ""
    };
    let body = if importable.is_empty() {
        empty(
            true,
            Tone::Blue,
            "No one to import",
            "None of the contacts in that file has a name.",
            r#"<a class="btn small outline" href="/people/import">Choose another file</a>"#,
        )
    } else {
        format!(
            r#"<form class="review" method="post" action="/people/import/confirm"><input type="hidden" name="token" value="{token}">
<div class="review-tools" hidden><input type="search" placeholder="Filter by name" aria-label="Filter by name"><button type="button" class="btn small outline" data-all>Select all</button><button type="button" class="btn small outline" data-none>Select none</button></div>
<div class="review-list">{rows}</div>
<div class="review-bar"><button type="submit"><span>Import <span class="count">{count}</span> selected</span></button><a class="btn outline" href="/people">Cancel</a></div>
</form>
<script>(function(){{var f=document.querySelector('form.review');if(!f)return;var t=f.querySelector('.review-tools');t.hidden=false;var rows=[].slice.call(f.querySelectorAll('.rrow'));var c=f.querySelector('.count');function upd(){{c.textContent=rows.filter(function(r){{return r.querySelector('input').checked}}).length}}
function setAll(v){{rows.forEach(function(r){{if(!r.hidden)r.querySelector('input').checked=v}});upd()}}
t.querySelector('[data-all]').onclick=function(){{setAll(true)}};t.querySelector('[data-none]').onclick=function(){{setAll(false)}};
t.querySelector('input').oninput=function(e){{var q=e.target.value.toLowerCase();rows.forEach(function(r){{r.hidden=!!q&&r.textContent.toLowerCase().indexOf(q)<0}})}};
f.addEventListener('change',upd);upd()}})();</script>"#,
            token = esc(v.token),
        )
    };
    let notice = v.notice.map(|n| format!(r#"<p class="err" role="alert">{}</p>"#, esc(n))).unwrap_or_default();
    format!(
        r#"{head}{top}<main class="narrow"><p style="margin:0"><a href="/people/import">← Choose a different file</a></p>
<h1 style="margin-top:8px">Choose who to bring in</h1><p class="subtitle">{summary}</p>
{notice}{hint}
<section class="box">{body}</section>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        summary = esc(&summary),
        foot = FOOT,
    )
}

/// What an import did.
pub struct ImportDone<'a> {
    pub created: usize,
    pub updated: usize,
    /// The people it created: (id, name), first few only.
    pub added: Vec<(&'a str, &'a str)>,
    /// Property names left out and how many, e.g. ("PHOTO", 3).
    pub ignored: Vec<(&'a str, usize)>,
}

/// Step 4: what was added, and where to go next.
pub fn import_done(menu: &AccountMenu, v: &ImportDone) -> String {
    let mut added = String::new();
    for (id, name) in &v.added {
        added.push_str(&format!(
            r#"<div class="hrow"><span class="face small-face {tint}" aria-hidden="true">{init}</span><div class="grow"><a href="/people/{id}">{name}</a></div></div>"#,
            tint = tint(id),
            init = esc(&initials(name)),
            id = esc(id),
            name = esc(name),
        ));
    }
    if v.created > v.added.len() {
        added.push_str(&format!(r#"<p class="muted"><a href="/people">and {} more on the People page</a></p>"#, v.created - v.added.len()));
    }
    let added_box = if added.is_empty() {
        String::new()
    } else {
        format!(r#"<section class="box"><h2>New people</h2>{added}</section>"#)
    };
    let notes = if v.ignored.is_empty() {
        String::new()
    } else {
        let list = v.ignored.iter().map(|(k, n)| format!("{k} ×{n}")).collect::<Vec<_>>().join(", ");
        let photos = if v.ignored.iter().any(|(k, _)| *k == "PHOTO") { " Photos come from the faces Immich recognises." } else { "" };
        format!(r#"<p class="muted">Left out of the import: {}.{photos}</p>"#, esc(&list))
    };
    format!(
        r#"{head}{top}<main class="narrow"><h1>Contacts imported</h1>
<div class="tiles"><div class="tile"><b>{created}</b><span>{added_word}</span></div><div class="tile"><b>{updated}</b><span>updated</span></div></div>
{added_box}{notes}
<h2 style="margin-top:32px">What next</h2>
<div class="ways">
<div class="way"><span class="ico" style="background:#DCE9F7">{ic_person}</span><h3>Match faces</h3><p>Link each person to their face in Immich so their photos show up.</p><a class="go" href="/" style="color:#1F4F85">See faces to review</a></div>
<div class="way"><span class="ico" style="background:#E1EEE6">{ic_tree}</span><h3>Connect them</h3><p>Say how people are related to you and the tree draws itself.</p><a class="go" href="/" style="color:#1F5C42">Open the tree</a></div>
<div class="way"><span class="ico" style="background:#FBE3D2">{ic_book}</span><h3>Import more</h3><p>Have another file? Add it the same way.</p><a class="go" href="/people/import" style="color:#8A3E0C">Import contacts</a></div>
</div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        created = v.created,
        updated = v.updated,
        added_word = if v.created == 1 { "person added" } else { "people added" },
        ic_person = ICON_PERSON,
        ic_tree = ICON_TREE,
        ic_book = ICON_BOOK,
        foot = FOOT,
    )
}

/// Home: the signed-in person's family tree with a panel for the selected person,
/// then "Around you" (`v.home`).
pub fn tree_page(menu: &AccountMenu, v: &TreeView) -> String {
    tree_inner(Some(menu), v)
}

/// Someone else's tree (`v.shared` set): read-only, with links inside the share.
/// `menu` is None for a visitor with a private link.
pub fn shared_tree_page(menu: Option<&AccountMenu>, v: &TreeView) -> String {
    tree_inner(menu, v)
}

fn tree_inner(menu: Option<&AccountMenu>, v: &TreeView) -> String {
    let sh = v.shared.as_ref();
    // Your own tree is Home ("/"); a shared one lives under its share.
    let tree_href = sh.map(|s| format!("{}/tree", s.base)).unwrap_or_else(|| "/".into());
    let person_href = |id: &str| match sh {
        Some(s) => format!("{}/people/{id}", s.base),
        None => format!("/people/{id}"),
    };
    let today = tree::today();
    let relation_of: HashMap<&str, &str> = v
        .tree
        .rows
        .iter()
        .flat_map(|(_, r)| r)
        .map(|n| match (sh, n.relation.as_str()) {
            // Labels are relative to the tree's owner; in a shared tree that isn't "You".
            (Some(s), "You") => (n.person_id.as_str(), s.from),
            (_, r) => (n.person_id.as_str(), r),
        })
        .collect();
    let mut canvas = String::new();
    for l in &v.layout.lines {
        canvas.push_str(&format!(
            r#"<div class="ln" style="left:{}px;top:{}px;width:{}px;height:{}px"></div>"#,
            l.x, l.y, l.w, l.h
        ));
    }
    for c in &v.layout.cards {
        let Some(p) = v.by_id.get(&c.person_id) else { continue };
        let href = format!("{tree_href}?p={}&g={}", p.id, v.gens);
        let style = format!("left:{}px;top:{}px", c.x, c.y);
        canvas.push_str(&tree_card(p, relation_of.get(p.id.as_str()).copied().unwrap_or(""), &href, p.id == v.selected, &style, sh));
        if let Some(b) = birthday_soon(p, today) {
            canvas.push_str(&format!(
                r#"<span class="bday" style="left:{}px;top:{}px" title="Birthday soon">{}</span>"#,
                c.x + tree::CARD_W - 74,
                c.y - 22,
                esc(&b)
            ));
        }
    }
    let toggle: String = [2, 3, 4]
        .iter()
        .map(|n| {
            format!(
                r#"<a href="{t}?p={p}&amp;g={n}"{on}>{n} generations</a>"#,
                t = esc(&tree_href),
                p = esc(&v.selected),
                on = if *n == v.gens { r#" class="on" aria-current="true""# } else { "" },
            )
        })
        .collect();
    let hint = if !v.rels.is_empty() {
        String::new()
    } else if let Some(s) = sh {
        format!(r#"<p class="muted">{} hasn't connected anyone in this tree yet.</p>"#, esc(s.from))
    } else if v.by_id.len() > 1 {
        let n = v.by_id.len() - 1;
        empty(
            false,
            Tone::Green,
            "Your tree starts with you",
            &format!(
                "You have {n} {} but none are connected yet. Open someone and add how they're related, for example “Sam is the child of you”.",
                if n == 1 { "person" } else { "people" }
            ),
            r#"<a class="btn" href="/people">Choose someone</a>"#,
        )
    } else {
        empty(
            false,
            Tone::Green,
            "Your tree starts with you",
            "Add the people in your family, then say how each one is related to you. The tree draws itself as you go.",
            r#"<a class="btn" href="/people#add-people">Add people</a>"#,
        )
    };

    // Side panel for the selected person.
    let panel = match v.by_id.get(&v.selected) {
        None => String::new(),
        Some(p) => {
            let mut parents = Vec::new();
            let mut partners = Vec::new();
            let mut children = Vec::new();
            let mut siblings = Vec::new();
            for r in v.rels {
                if let Some((other, how)) = r.from_side(&p.id) {
                    // `how` is how p relates to other.
                    match how {
                        people::Relation::ChildOf => parents.push(other),
                        people::Relation::ParentOf => children.push(other),
                        people::Relation::PartnerOf => partners.push(other),
                        people::Relation::SiblingOf => siblings.push(other),
                    }
                }
            }
            let group = |title: &str, ids: &[String], first: bool| {
                if ids.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<div class="grp{}"><span>{title}</span><div>{}</div></div>"#,
                        if first { " first" } else { "" },
                        name_chips(ids, v.by_id, v.gens, &tree_href)
                    )
                }
            };
            let groups = [
                ("Parents", &parents),
                ("Partner", &partners),
                ("Children", &children),
                ("Siblings", &siblings),
            ];
            let mut body = String::new();
            let mut first = true;
            for (t, ids) in groups {
                if !ids.is_empty() {
                    body.push_str(&group(t, ids, first));
                    first = false;
                }
            }
            if body.is_empty() {
                body = r#"<p class="muted first" style="margin:0;padding-top:12px;border-top:1px solid #EDF1ED">No relatives added yet.</p>"#.into();
            }
            let sub = lifespan(p).unwrap_or_else(|| relation_of.get(p.id.as_str()).copied().unwrap_or("").to_string());
            let linked = if p.immich_person_id.is_some() {
                r#"<span class="chip blue" style="align-self:flex-start;margin:0">Linked to Immich</span>"#
            } else {
                ""
            };
            let actions = match sh {
                Some(_) => format!(r#"<a class="btn" href="{}">Open profile</a>"#, esc(&person_href(&p.id))),
                None => format!(
                    r#"<a class="btn" href="/people/{id}">Open profile</a><a class="btn outline" href="/people/{id}/relatives/new">Add a relative</a>"#,
                    id = esc(&p.id)
                ),
            };
            let linked = if sh.is_some() { "" } else { linked };
            format!(
                r#"<aside class="panel" aria-label="Selected person"><div class="who">{face}<div><h2>{name}</h2><span class="muted">{sub}</span></div></div>{linked}{body}
{actions}</aside>"#,
                face = face_in(p, "face", sh),
                name = esc(&p.display_name),
                sub = esc(&sub),
            )
        }
    };

    let unconnected = if v.tree.unconnected.is_empty() {
        String::new()
    } else {
        let cards: String = v
            .tree
            .unconnected
            .iter()
            .filter_map(|id| v.by_id.get(id))
            .map(|p| match sh {
                Some(_) => tree_card(p, "Not connected yet", &person_href(&p.id), false, "", sh),
                None => tree_card(p, "Not connected yet", &format!("/people/{}/relatives/new", p.id), false, "", None),
            })
            .collect();
        match sh {
            Some(s) => format!(
                r#"<section class="box"><h2>Also in {}'s people</h2><div class="loose">{cards}</div></section>"#,
                esc(s.from)
            ),
            None => format!(
                r#"<section class="box"><h2>Not connected to you yet</h2><p class="muted">Open someone and add how they're related to place them in the tree.</p><div class="loose">{cards}</div></section>"#
            ),
        }
    };
    let count = v.by_id.len();
    format!(
        r#"{head}{top}<main>
<div class="tree-head"><div><h1>{title}</h1><p class="subtitle">{count} {noun} in {whose} tree</p></div>
<div class="legend"><span class="k"><span class="sw-sel"></span>Selected</span><span class="k"><span class="sw-bd"></span>Birthday soon</span><nav class="toggle" aria-label="Generations shown">{toggle}</nav>{new_story}</div></div>
{hint}
<div class="tree-row" id="tree"><div class="tree-wrap"><div class="canvas" style="width:{w}px;height:{h}px">{canvas}</div></div>{panel}</div>
{unconnected}{around}
<script>(function(){{var c=document.querySelector('.tcard.sel'),w=document.querySelector('.tree-wrap');if(c&&w){{w.scrollLeft=Math.max(0,c.offsetLeft+c.offsetWidth/2-w.clientWidth/2);}}}})();</script>
{foot}"#,
        head = HEAD,
        top = top(menu, if sh.is_some() { "shared" } else { "home" }),
        new_story = match v.home {
            Some(h) => format!(r#"<a class="btn orange small" href="/journal/new?d={}&amp;p={}">New story</a>"#, esc(&h.today), esc(&h.me.id)),
            None => String::new(),
        },
        around = v.home.map(around_you).unwrap_or_default(),
        noun = if count == 1 { "person" } else { "people" },
        title = match sh {
            Some(s) => format!("{}\u{2019}s family tree", esc(s.from)),
            None => "Family tree".into(),
        },
        whose = match sh {
            Some(s) => format!("{}\u{2019}s", esc(s.from)),
            None => "your".into(),
        },
        w = v.layout.width,
        h = v.layout.height,
        foot = FOOT,
    )
}

/// Someone else's people, opened from Shared or a private link: names (and faces
/// with the tree), each linking to their shared profile.
pub fn shared_people_page(menu: Option<&AccountMenu>, sh: &SharedTree, list: &[PersonView], tree: bool) -> String {
    let rows: String = list
        .iter()
        .map(|p| {
            format!(
                r#"<div class="hrow">{face}<div class="grow"><a href="{href}">{name}</a></div></div>"#,
                face = face_in(p, "face small-face", Some(sh)),
                href = esc(&format!("{}/people/{}", sh.base, p.id)),
                name = esc(&p.display_name),
            )
        })
        .collect();
    let rows = if rows.is_empty() { r#"<p class="muted">No one here yet.</p>"#.to_string() } else { rows };
    let tree_btn = if tree { format!(r#"<p><a class="btn outline small" href="{}/tree">See the family tree</a></p>"#, esc(sh.base)) } else { String::new() };
    format!(
        r#"{head}{top}<main class="narrow"><h1>{from}’s people</h1><p class="subtitle">Shared with you by {from}. Read-only.</p>{tree_btn}<section class="box">{rows}</section>{foot}"#,
        head = HEAD,
        top = top(menu, "shared"),
        from = esc(sh.from),
        foot = FOOT,
    )
}

/// One person in someone else's share: their face, the details shared with you,
/// and (with the tree) how they're related. Fields were filtered before this.
pub fn shared_person(
    menu: Option<&AccountMenu>,
    sh: &SharedTree,
    p: &PersonView,
    names: &HashMap<String, &str>,
    rels: &[RelationshipRow],
    tree: bool,
) -> String {
    let fields: String = p
        .fields
        .iter()
        .map(|f| format!(r#"<tr><th scope="row">{}</th><td>{}</td></tr>"#, kind_label(&f.kind, &f.label), esc(&f.value)))
        .collect();
    let details = if fields.is_empty() {
        String::new()
    } else {
        format!(r#"<section class="box" id="details"><h2>Details</h2><table>{fields}</table></section>"#)
    };
    let mut rel_rows = String::new();
    if tree {
        for r in rels {
            if let Some((other, how)) = r.from_side(&p.id) {
                let Some(oname) = names.get(&other) else { continue };
                rel_rows.push_str(&format!(
                    r#"<tr><td>{name} is the <strong>{how}</strong> of <a href="{href}">{oname}</a></td></tr>"#,
                    name = esc(&p.display_name),
                    how = how.phrase(),
                    href = esc(&format!("{}/people/{other}", sh.base)),
                    oname = esc(oname),
                ));
            }
        }
        if rel_rows.is_empty() {
            rel_rows.push_str(r#"<tr><td class="muted">No relationships yet.</td></tr>"#);
        }
    }
    let rels_box = if tree { format!(r#"<section class="box" id="relationships"><h2>Relationships</h2><table>{rel_rows}</table></section>"#) } else { String::new() };
    let back = if tree {
        format!(r#"<a href="{}/tree?p={}">← {}’s tree</a>"#, esc(sh.base), esc(&p.id), esc(sh.from))
    } else {
        format!(r#"<a href="{}/people">← {}’s people</a>"#, esc(sh.base), esc(sh.from))
    };
    let nothing = if details.is_empty() && !tree { r#"<p class="muted">Nothing else about them is shared with you.</p>"# } else { "" };
    format!(
        r#"{head}{top}<main class="narrow"><p style="margin:0">{back}</p><h1 class="person-title" style="display:flex;align-items:center;gap:12px">{face} <span>{name}</span></h1><p class="subtitle">In {from}’s family. Read-only.</p>
{rels_box}{details}{nothing}{foot}"#,
        head = HEAD,
        top = top(menu, "shared"),
        face = face_in(p, "face", Some(sh)),
        name = esc(&p.display_name),
        from = esc(sh.from),
        foot = FOOT,
    )
}

fn toggle_form(action: &str, private: bool, text: &str) -> String {
    format!(
        r#"<form class="inline" method="post" action="{action}"><input type="hidden" name="private" value="{v}"><button type="submit">{text}</button></form>"#,
        action = esc(action),
        v = if private { "1" } else { "0" },
        text = esc(text),
    )
}

fn kind_label(kind: &str, label: &str) -> String {
    let name = people::kind(kind).map(|k| k.label).unwrap_or(kind);
    if kind == "custom" && !label.is_empty() {
        esc(label)
    } else if label.is_empty() {
        esc(name)
    } else {
        format!("{} <span class=\"muted\">({})</span>", esc(name), esc(label))
    }
}

pub fn people(
    menu: &AccountMenu,
    list: &[PersonView],
    private_kinds: &HashSet<String>,
    notice: Option<&str>,
    query: &str,
) -> String {
    let q = query.trim().to_lowercase();
    let list: Vec<&PersonView> = list
        .iter()
        .filter(|p| q.is_empty() || p.display_name.to_lowercase().contains(&q))
        .collect();
    let notice = notice
        .map(|n| format!(r#"<p class="notice" role="status">{}</p>"#, esc(n)))
        .unwrap_or_default();

    let mut kinds = String::new();
    for k in people::KINDS {
        let private = private_kinds.contains(k.id);
        kinds.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(k.label),
            if private { r#"<span class="tag">Private for everyone</span>"# } else { "" },
            toggle_form(
                &format!("/privacy/{}", k.id),
                !private,
                if private { "Stop hiding" } else { "Hide for everyone" },
            ),
        ));
    }

    let mut people_html = String::new();
    if list.is_empty() {
        let shown = query.trim();
        people_html.push_str(&if q.is_empty() {
            empty(true, Tone::Blue, "No people yet", "Import contacts above, or add someone by hand.", "")
        } else {
            empty(
                true,
                Tone::Blue,
                &format!("No one matches “{}”", esc(shown)),
                "Check the spelling, or add them as someone new.",
                &format!(
                    r#"<form method="post" action="/people/new"><input type="hidden" name="name" value="{}"><button class="btn small" type="submit">Add “{}”</button></form>"#,
                    esc(shown),
                    esc(shown),
                ),
            )
        });
    }
    for p in &list {
        people_html.push_str(&format!(
            r#"<section class="box" id="p-{id}"><h3 style="margin-top:0"><a href="/people/{id}">{name}</a>{you}</h3><table>{rows}</table><details class="add"><summary>Add a detail</summary>{add}</details></section>"#,
            id = esc(&p.id),
            add = add_field_form(&p.id, "people"),
            name = esc(&p.display_name),
            you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
            rows = field_rows(p, false),
        ));
    }
    format!(
        r#"{head}{top}<main class="narrow"><h1>People</h1>{notice}{search}
<section class="box" id="add-people"><h2>Add people</h2>
<p>Bring people in from your address book. You choose who comes in before anything is added.</p>
<p><a class="btn" href="/people/import">Import contacts</a></p>
<p class="muted">Photos aren't imported; faces come from Immich. Open a person to link their face and add relationships.</p>
<details class="add"><summary>Or add someone by hand</summary>
<form method="post" action="/people/new"><label>Name<input name="name" required maxlength="200" autocomplete="off"></label><button type="submit">Add person</button></form>
</details></section>
<section class="box" id="private-for-everyone">
<h2>Private for everyone</h2>
<p class="muted">A hidden kind is never shown to anyone you share with, for every person in your tree. You can also make a single field private on one person below. A field is hidden if either applies. You always see everything.</p>
<table>{kinds}</table>
</section>
<h2 style="margin-top:40px">{count} {noun}</h2>
{people_html}
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        count = list.len(),
        noun = if list.len() == 1 { "person" } else { "people" },
        search = if q.is_empty() {
            String::new()
        } else {
            format!(r#"<p class="subtitle">Showing people matching “{}”. <a href="/people">Show everyone</a></p>"#, esc(query.trim()))
        },
        foot = FOOT,
    )
}

/// Field rows with privacy buttons. `on_person`: shown on the person's own page
/// (buttons return there), else on the People page.
fn field_rows(p: &PersonView, on_person: bool) -> String {
    let from = if on_person { "person" } else { "people" };
    let back_input = format!(r#"<input type="hidden" name="from" value="{from}">"#);
    let pid = esc(&p.id);
    let mut rows = String::new();
    for f in &p.fields {
            let status = match (f.private_everywhere, f.private_here) {
                (true, _) => r#"<span class="tag">Private: hidden for everyone</span>"#,
                (false, true) => r#"<span class="tag">Private</span>"#,
                (false, false) => "",
            };
            let button = if f.private_everywhere {
            String::new()
        } else {
            toggle_form(
                &format!("/people/{}/fields/{}/private", p.id, f.id),
                !f.private_here,
                if f.private_here { "Make shareable" } else { "Make private" },
            )
            .replace(r#"<button"#, &format!("{back_input}<button"))
        };
        let button = if f.manual {
            format!(
                r#"{button} <form class="inline" method="post" action="/people/{pid}/fields/{id}/delete">{back_input}<button type="submit">Remove</button></form>"#,
                id = f.id,
            )
        } else {
            button
        };
        rows.push_str(&format!(
            r#"<tr id="f-{pid}-{id}"><td>{kind}</td><td>{value}</td><td>{status}</td><td>{button}</td></tr>"#,
            id = f.id,
            kind = kind_label(&f.kind, &f.label),
            value = esc(&f.value).replace('\n', "<br>"),
        ));
    }
    if rows.is_empty() {
        rows.push_str(r#"<tr><td class="muted">No details yet.</td></tr>"#);
    }
    rows
}

/// Type in a detail. `from`: "person" or "people", the page to return to.
fn add_field_form(person_id: &str, from: &str) -> String {
    let options: String = people::KINDS
        .iter()
        .map(|k| format!(r#"<option value="{}">{}</option>"#, k.id, esc(k.label)))
        .collect();
    format!(
        r#"<form class="add-field" method="post" action="/people/{person_id}/fields"><input type="hidden" name="from" value="{from}">
<label>Kind<select name="kind">{options}</select></label>
<label>Label <span class="muted">(optional, e.g. “Work”; for Other, the field's name, e.g. “Shoe size”)</span><input name="label" maxlength="100" autocomplete="off"></label>
<label>Value<textarea name="value" rows="2" maxlength="4000" required></textarea></label>
<button type="submit">Add detail</button></form>"#,
        from = esc(from),
    )
}

fn suggested(display: &str, immich_name: &str) -> bool {
    let first = |s: &str| s.split_whitespace().next().unwrap_or("").to_lowercase();
    !immich_name.is_empty()
        && (immich_name.eq_ignore_ascii_case(display) || first(immich_name) == first(display))
}

pub fn person(
    menu: &AccountMenu,
    p: &PersonView,
    everyone: &[PersonView],
    names: &HashMap<String, &str>,
    rels: &[RelationshipRow],
    faces: &Result<Vec<ImmichPerson>, String>,
    entries: &[EntryView],
    notice: Option<&str>,
) -> String {
    let name = esc(&p.display_name);
    let journal_rows: String = entries
        .iter()
        .rev()
        .map(|e| {
            format!(
                r#"<li><span class="when">{date}</span> <a href="{href}">{title}</a>{n}</li>"#,
                date = esc(&journal::long_date(&e.doc.date)),
                href = esc(&format!("{}#e-{}", day_href(&e.doc.date, &p.id), e.id)),
                title = esc(&entry_title(e)),
                n = match e.doc.photos.len() {
                    0 => String::new(),
                    1 => r#" <span class="muted">· 1 photo</span>"#.to_string(),
                    n => format!(r#" <span class="muted">· {n} photos</span>"#),
                },
            )
        })
        .collect();
    let journal_block = format!(
        r#"<section class="box" id="journal"><h2>Journal</h2>{list}<p><a class="btn orange" href="/journal/new?d={today}&amp;p={pid}">New entry about {name}</a> <a class="btn outline" href="/people/{pid}/journal">Open their journal</a></p></section>"#,
        list = if journal_rows.is_empty() { "<p class=\"muted\">No stories yet.</p>".to_string() } else { format!(r#"<ul class="jlist">{journal_rows}</ul>"#) },
        today = journal::today(),
        pid = esc(&p.id),
    );
    let notice = notice
        .map(|n| format!(r#"<p class="err" role="alert">{}</p>"#, esc(n)))
        .unwrap_or_default();

    // --- Immich face ---
    let current = match &p.immich_person_id {
        Some(_) => format!(
            r#"<p>{face} Linked to this face in Immich.</p><p><a class="btn small" href="/people/{id}/photos">See their photos</a></p><form class="inline" method="post" action="/people/{id}/immich/unlink"><button type="submit">Unlink</button></form>"#,
            face = face(p, "face small-face"),
            id = p.id,
        ),
        None => "<p class=\"muted\">Not linked to a face yet. Pick their face below.</p>".to_string(),
    };
    let picker = match faces {
        Err(msg) => format!(r#"<p class="err">{}</p>"#, esc(msg)),
        Ok(list) if list.is_empty() => {
            "<p class=\"muted\">Immich hasn't found any faces yet. Faces appear once Immich has scanned your photos.</p>".to_string()
        }
        Ok(list) => {
            let mut sorted: Vec<&ImmichPerson> = list.iter().collect();
            sorted.sort_by_key(|f| (!suggested(&p.display_name, &f.name), f.name.is_empty(), f.name.to_lowercase()));
            let linked_elsewhere: HashMap<&str, &str> = everyone
                .iter()
                .filter(|o| o.id != p.id)
                .filter_map(|o| o.immich_person_id.as_deref().map(|i| (i, o.display_name.as_str())))
                .collect();
            let mut out = String::from(r#"<div class="faces">"#);
            for f in sorted {
                let label = if f.name.is_empty() { "Unnamed".to_string() } else { f.name.clone() };
                let note = if p.immich_person_id.as_deref() == Some(f.id.as_str()) {
                    "Linked".to_string()
                } else if let Some(other) = linked_elsewhere.get(f.id.as_str()) {
                    format!("Linked to {other}")
                } else if suggested(&p.display_name, &f.name) {
                    "Suggested".to_string()
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    r#"<form class="facepick" method="post" action="/people/{pid}/immich"><input type="hidden" name="immich_person_id" value="{fid}"><button type="submit" title="Link {pname} to this face"><img src="/immich/people/{fid}/thumbnail" alt="" loading="lazy"><span>{label}</span><span class="rel">{note}</span></button></form>"#,
                    pid = p.id,
                    fid = esc(&f.id),
                    pname = name,
                    label = esc(&label),
                    note = esc(&note),
                ));
            }
            out.push_str("</div>");
            out
        }
    };

    // --- Relationships ---
    let mut rel_rows = String::new();
    for r in rels {
        if let Some((other, how)) = r.from_side(&p.id) {
            let other_name = names.get(&other).copied().unwrap_or("someone");
            rel_rows.push_str(&format!(
                r#"<tr><td>{name} is the <strong>{how}</strong> of <a href="/people/{other}">{oname}</a></td><td><form class="inline" method="post" action="/people/{pid}/relationships/delete"><input type="hidden" name="relation" value="{how}"><input type="hidden" name="other" value="{other}"><button type="submit">Remove</button></form></td></tr>"#,
                how = how.phrase(),
                other = esc(&other),
                oname = esc(other_name),
                pid = esc(&p.id),
            ));
        }
    }
    if rel_rows.is_empty() {
        rel_rows.push_str(r#"<tr><td class="muted">No relationships yet.</td></tr>"#);
    }
    let add_form = format!(r#"<p style="margin:16px 0 0"><a class="btn" href="/people/{}/relatives/new">Add a relative</a></p>"#, esc(&p.id));

    format!(
        r#"{head}{top}<main class="narrow">{subnav}<h1 class="person-title" style="display:flex;align-items:center">{face} {name}{you}</h1>{claim}{notice}
<section class="box" id="relationships"><h2>Relationships</h2><table>{rel_rows}</table>{add_form}</section>
{journal_block}
<section class="box" id="immich"><h2>Face in Immich</h2>{current}{picker}</section>
<section class="box" id="details"><h2>Details</h2><table>{fields}</table><h4>Add a detail</h4>{add}</section>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), "people"),
        face = face(p, "face"),
        // The People link lives here on your own page, not in the phone's bottom bar.
        subnav = if p.is_self {
            format!(r#"<nav class="subnav" aria-label="Profile"><a href="/people">People</a><a href="/people/{id}/journal">Journal</a><a href="/people/{id}/photos">Photos</a></nav>"#, id = esc(&p.id))
        } else {
            String::new()
        },
        you = if p.is_self { r#" <span class="muted">(you)</span>"# } else { "" },
        claim = if p.is_self {
            String::new()
        } else {
            format!(
                r#"<form class="inline" method="post" action="/people/{id}/me" style="display:block;margin-top:12px"><button type="submit" title="Centre your tree and journal on {name}">This is me</button></form>"#,
                id = esc(&p.id)
            )
        },
        fields = field_rows(p, true),
        add = add_field_form(&p.id, "person"),
        foot = FOOT,
    )
}


// ---------------------------------------------------------------- journal

/// "/people/<person>/journal?m=2026-12&d=2026-12-07": a day in someone's journal.
fn day_href(date: &str, person: &str) -> String {
    format!("/people/{person}/journal?m={}&d={date}", date.get(..7).unwrap_or(""))
}

/// "Only you" or "Close family, Cousins".
fn audience_line(groups: &[store::GroupDoc], doc: &store::EntryDoc) -> String {
    let names: Vec<&str> = groups.iter().filter(|g| doc.shared_with.contains(&g.id)).map(|g| g.name.as_str()).collect();
    if names.is_empty() {
        r#"<p class="muted audience">Only you can see this.</p>"#.to_string()
    } else {
        format!(r#"<p class="muted audience">Shared with {}</p>"#, esc(&names.join(", ")))
    }
}

fn entry_title(e: &EntryView) -> String {
    if !e.doc.title.is_empty() {
        return e.doc.title.clone();
    }
    let first = e.doc.story.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if first.is_empty() {
        "Untitled".to_string()
    } else if first.chars().count() > 60 {
        format!("{}…", first.chars().take(60).collect::<String>().trim_end())
    } else {
        first.to_string()
    }
}

/// Plain text story as paragraphs: blank lines split paragraphs, single line breaks stay.
fn story_html(story: &str) -> String {
    story
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>", esc(p).replace('\n', "<br>")))
        .collect()
}

fn asset_img(id: &str) -> String {
    format!(r#"<img src="/immich/assets/{id}/thumbnail" alt="" loading="lazy">"#, id = esc(id))
}

pub struct JournalView<'a> {
    pub month: journal::Month,
    /// The day shown on the right, `YYYY-MM-DD`.
    pub selected: String,
    pub today: String,
    /// Whose journal.
    pub person: &'a PersonView,
    /// Every entry about them (all months), oldest first.
    pub entries: &'a [EntryView],
    /// The owner's groups, to say who can see each entry.
    pub groups: &'a [store::GroupDoc],
    pub notice: Option<&'a str>,
}

pub fn journal_page(menu: &AccountMenu, v: &JournalView) -> String {
    let pid = v.person.id.as_str();
    let mut by_day: HashMap<&str, Vec<&EntryView>> = HashMap::new();
    for e in v.entries {
        by_day.entry(e.doc.date.as_str()).or_default().push(e);
    }
    let m = v.month;
    let month_href = |mm: journal::Month| esc(&format!("/people/{pid}/journal?m={}", mm.key()));

    // Calendar grid.
    let mut grid = String::from("<table><thead><tr>");
    for d in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] {
        grid.push_str(&format!("<th>{d}</th>"));
    }
    grid.push_str("</tr></thead><tbody>");
    for week in m.weeks() {
        grid.push_str("<tr>");
        for cell in week {
            let Some(day) = cell else {
                grid.push_str("<td></td>");
                continue;
            };
            let date = m.date(day);
            let list = by_day.get(date.as_str());
            let count = list.map_or(0, Vec::len);
            let photo = list.and_then(|l| l.iter().find_map(|e| e.doc.photos.first()));
            let mut class = String::from("day");
            if count > 0 {
                class.push_str(" has");
            }
            if photo.is_some() {
                class.push_str(" photo");
            }
            if date == v.today {
                class.push_str(" today");
            }
            if date == v.selected {
                class.push_str(" sel");
            }
            // Days that haven't happened yet: nothing to write about (unless a
            // hand-edited file put something there).
            if date > v.today && count == 0 {
                grid.push_str(&format!(r#"<td><span class="day future" aria-disabled="true"><span class="n">{day}</span></span></td>"#));
                continue;
            }
            let style = photo
                .map(|id| format!(r#" style="background-image:linear-gradient(#0003,#0003),url('/immich/assets/{}/thumbnail')""#, esc(id)))
                .unwrap_or_default();
            let label = format!(
                "{}{}",
                journal::long_date(&date),
                match count {
                    0 => String::new(),
                    1 => ", 1 entry".to_string(),
                    n => format!(", {n} entries"),
                }
            );
            grid.push_str(&format!(
                r#"<td><a class="{class}" href="{href}"{style} aria-label="{label}"{cur}><span class="n">{day}</span>{cnt}</a></td>"#,
                href = esc(&day_href(&date, pid)),
                label = esc(&label),
                cur = if date == v.selected { r#" aria-current="date""# } else { "" },
                cnt = if count > 0 { format!(r#"<span class="cnt">{count}</span>"#) } else { String::new() },
            ));
        }
        grid.push_str("</tr>");
    }
    grid.push_str("</tbody></table>");

    // This month at a glance.
    let key = m.key();
    let month_items: String = v
        .entries
        .iter()
        .filter(|e| e.doc.date.starts_with(&key))
        .map(|e| {
            format!(
                r#"<li><span class="when">{d}</span><a href="{href}">{t}</a></li>"#,
                d = esc(e.doc.date[8..10].trim_start_matches('0')),
                href = esc(&day_href(&e.doc.date, pid)),
                t = esc(&entry_title(e)),
            )
        })
        .collect();
    let month_list = if month_items.is_empty() {
        r#"<p class="muted" style="margin:12px 0 4px">Nothing written this month yet. Pick a day to start.</p>"#.to_string()
    } else {
        format!(r#"<ul class="month-list">{month_items}</ul>"#)
    };

    // The selected day.
    let new_href = format!("/journal/new?d={}&p={pid}", v.selected);
    let mut day_entries = String::new();
    for e in by_day.get(v.selected.as_str()).map(Vec::as_slice).unwrap_or(&[]) {
        let photos: String = e
            .doc
            .photos
            .iter()
            .map(|id| {
                format!(
                    r#"<a href="/immich/assets/{id}/thumbnail?size=preview" target="_blank" rel="noopener">{img}</a>"#,
                    id = esc(id),
                    img = asset_img(id)
                )
            })
            .collect();
        day_entries.push_str(&format!(
            r#"<article class="entry" id="e-{id}"><h3>{title}</h3><div class="story">{story}</div>{photos}{aud}<p><a class="btn outline small" href="/journal/{pid}/{id}/edit">Edit</a></p></article>"#,
            id = esc(&e.id),
            pid = esc(&e.person_id),
            title = esc(&entry_title(e)),
            aud = audience_line(v.groups, &e.doc),
            story = story_html(&e.doc.story),
            photos = if photos.is_empty() { String::new() } else { format!(r#"<div class="photos">{photos}</div>"#) },
        ));
    }
    if day_entries.is_empty() {
        let cta = |label: &str| format!(r#"<a class="btn orange" href="{}">{label}</a>"#, esc(&new_href));
        day_entries = if v.entries.is_empty() {
            empty(
                false,
                Tone::Orange,
                &format!("No stories about {} yet", esc(&v.person.display_name)),
                "Write down a memory: a first word, a trip, a recipe. Stories stay private to you until you share them with a group.",
                &cta("Write the first story"),
            )
        } else if v.selected > v.today {
            String::new()
        } else {
            empty(true, Tone::Orange, "Nothing written for this day", "Stories you write for this day show up here and on each person's page.", "")
        };
    }

    let p = v.person;

    format!(
        r#"{head}{top}<main>
<div class="tree-head"><div><h1 class="person-title" style="display:flex;align-items:center;gap:12px">{face} <span>{title}</span></h1><p class="subtitle"><a href="/people/{pid}">Back to {name}</a></p></div></div>
{notice}
<div class="jrow">
<section class="cal" aria-label="Calendar"><div class="cal-head"><a href="{prev}" aria-label="Previous month">‹</a><h2>{mname}</h2><a href="{next}" aria-label="Next month">›</a></div>
{grid}{month_list}<p style="margin:8px 0 0"><a href="{todayh}" class="muted">Go to today</a></p></section>
<section class="dayview" aria-live="polite"><div class="dh"><div><span class="when">{wday}</span><h2>{long}</h2></div>{new_btn}</div>
{day_entries}</section>
</div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), if p.is_self { "" } else { "people" }),
        face = face(p, "face"),
        title = if p.is_self { "Your journal".to_string() } else { format!("Journal about {}", esc(&p.display_name)) },
        pid = esc(pid),
        name = if p.is_self { "your page".to_string() } else { esc(&p.display_name) },
        notice = v.notice.map(|n| format!(r#"<p class="notice" role="status">{}</p>"#, esc(n))).unwrap_or_default(),
        prev = month_href(m.prev()),
        next = month_href(m.next()),
        mname = esc(&m.name()),
        todayh = esc(&day_href(&v.today, pid)),
        wday = journal::weekday_name(&v.selected),
        long = esc(&journal::long_date(&v.selected)),
        new_btn = if v.selected > v.today {
            r#"<span class="muted">This day hasn't happened yet.</span>"#.to_string()
        } else {
            format!(r#"<a class="btn orange" href="{}">New entry</a>"#, esc(&new_href))
        },
        foot = FOOT,
    )
}

/// Photos the entry form offers.
pub struct PhotoChoices {
    /// Taken on the entry's day.
    pub day: Result<Vec<Asset>, String>,
    /// With the person's linked Immich face: (their name, photos). None if not linked.
    pub person: Option<(String, Result<Vec<Asset>, String>)>,
}

pub struct EntryForm<'a> {
    /// (person id, entry id) when editing.
    pub editing: Option<(&'a str, &'a str)>,
    /// Who it's about.
    pub person: &'a str,
    pub people: &'a [PersonView],
    pub doc: &'a store::EntryDoc,
    pub photos: &'a PhotoChoices,
    /// The owner's groups, to pick who can see it.
    pub groups: &'a [store::GroupDoc],
    pub error: Option<&'a str>,
}

fn photo_boxes(list: &[Asset], chosen: &[String], shown: &mut HashSet<String>) -> String {
    let mut out = String::new();
    for a in list {
        if !shown.insert(a.id.clone()) {
            continue;
        }
        out.push_str(&format!(
            r#"<label title="{when}"><input type="checkbox" name="photo" value="{id}"{chk}>{img}{vid}</label>"#,
            when = esc(&a.local_date_time.get(..16).unwrap_or("").replace('T', " ")),
            id = esc(&a.id),
            chk = if chosen.contains(&a.id) { " checked" } else { "" },
            img = asset_img(&a.id),
            vid = if a.kind == "VIDEO" { r#"<span class="vid">Video</span>"# } else { "" },
        ));
    }
    out
}

pub fn entry_form(menu: &AccountMenu, f: &EntryForm) -> String {
    let d = f.doc;
    let mut shown: HashSet<String> = HashSet::new();
    // Photos already in the entry come first, checked.
    let chosen_assets: Vec<Asset> =
        d.photos.iter().map(|id| Asset { id: id.clone(), local_date_time: String::new(), kind: String::new() }).collect();
    let chosen = photo_boxes(&chosen_assets, &d.photos, &mut shown);
    let day = match &f.photos.day {
        Ok(list) => {
            let boxes = photo_boxes(list, &d.photos, &mut shown);
            if list.is_empty() {
                format!(r#"<p class="muted">No photos in Immich from {}.</p>"#, esc(&journal::long_date(&d.date)))
            } else if boxes.is_empty() {
                String::new()
            } else {
                format!(r#"<h4>Taken on {}</h4><div class="pick">{boxes}</div>"#, esc(&journal::long_date(&d.date)))
            }
        }
        Err(e) => format!(r#"<p class="err">{}</p>"#, esc(e)),
    };
    let person = match &f.photos.person {
        None => String::new(),
        Some((name, Err(e))) => format!(r#"<p class="err">Photos with {}: {}</p>"#, esc(name), esc(e)),
        Some((name, Ok(list))) => {
            let boxes = photo_boxes(list, &d.photos, &mut shown);
            if boxes.is_empty() {
                String::new()
            } else {
                format!(
                    r#"<details class="add"><summary>Photos with {n} (newest {c})</summary><div class="pick">{boxes}</div></details>"#,
                    n = esc(name),
                    c = list.len()
                )
            }
        }
    };
    let chosen_block = if chosen.is_empty() {
        String::new()
    } else {
        format!(r#"<h4>In this entry</h4><div class="pick">{chosen}</div>"#)
    };
    let options: String = f
        .people
        .iter()
        .map(|p| {
            format!(
                r#"<option value="{id}"{sel}>{n}{you}</option>"#,
                id = esc(&p.id),
                sel = if p.id == f.person { " selected" } else { "" },
                n = esc(&p.display_name),
                you = if p.is_self { " (you)" } else { "" },
            )
        })
        .collect();
    let (action, heading, cancel, delete) = match f.editing {
        Some((pid, id)) => (
            format!("/journal/{}/{}", esc(pid), esc(id)),
            "Edit entry",
            esc(&format!("{}#e-{id}", day_href(&d.date, pid))),
            format!(
                r#"<form method="post" action="/journal/{pid}/{id}/delete" style="margin-top:24px" onsubmit="return confirm('Delete this entry? This can\'t be undone.')"><button type="submit" class="outline">Delete this entry</button></form>"#,
                pid = esc(pid),
                id = esc(id)
            ),
        ),
        None => ("/journal".to_string(), "New entry", esc(&day_href(&d.date, f.person)), String::new()),
    };
    let audience = if f.groups.is_empty() {
        r#"<p class="muted">Only you can see this. To share stories, <a href="/groups">make a group</a> first.</p>"#.to_string()
    } else {
        let boxes: String = f
            .groups
            .iter()
            .map(|g| {
                format!(
                    r#"<label class="check"><input type="checkbox" name="group" value="{id}"{chk}> {n} <span class="muted">({c})</span></label>"#,
                    id = esc(&g.id),
                    chk = if d.shared_with.contains(&g.id) { " checked" } else { "" },
                    n = esc(&g.name),
                    c = match g.members.len() {
                        1 => "1 person".to_string(),
                        n => format!("{n} people"),
                    },
                )
            })
            .collect();
        format!(r#"<p class="muted">Leave them all unticked to keep it to yourself. <a href="/groups">Manage groups</a></p>{boxes}"#)
    };
    format!(
        r#"{head}{top}<main class="narrow"><div class="box">
<h1>{heading}</h1>{err}
<form method="post" action="{action}" style="margin-top:20px">
<label>Who is it about<select name="person">{options}</select></label>
<label>Day<input type="date" name="date" required max="{max}" value="{date}"></label>
<label>Title<input name="title" maxlength="200" value="{title}" placeholder="Optional"></label>
<label>Story<textarea name="story" rows="10" placeholder="What happened?">{story}</textarea></label>
<h3>Photos from Immich</h3><p class="muted">Tick the photos this story is about. Photos come from the day above; change the day and save to see that day's photos here.</p>
{chosen_block}{day}{person}
<h3>Who can see this</h3>{audience}
<button type="submit">Save</button> <a class="btn outline" href="{cancel}">Cancel</a>
</form>{delete}</div>
{foot}"#,
        head = HEAD,
        top = top(Some(menu), ""),
        err = error_block(f.error),
        date = esc(&d.date),
        max = journal::today(),
        title = esc(&d.title),
        story = esc(&d.story),
        foot = FOOT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html() {
        assert_eq!(esc(r#"<a href="x">'&'</a>"#), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;");
        let page = login(Some("<script>"), "\"><script>");
        assert!(!page.contains("<script>"));
    }

    fn person(id: &str, name: &str, face: Option<&str>, fields: &[(&str, &str)]) -> PersonView {
        PersonView {
            id: id.into(),
            display_name: name.into(),
            immich_person_id: face.map(String::from),
            is_self: false,
            fields: fields
                .iter()
                .enumerate()
                .map(|(i, (k, v))| people::FieldView {
                    id: i,
                    kind: (*k).into(),
                    label: (*k).into(),
                    value: (*v).into(),
                    private_here: false,
                    private_everywhere: false,
                    manual: false,
                })
                .collect(),
        }
    }

    fn face(id: &str, name: &str, hidden: bool) -> ImmichPerson {
        ImmichPerson { id: id.into(), name: name.into(), is_hidden: hidden }
    }

    #[test]
    fn suggests_faces_by_name_and_counts_the_rest() {
        let people = vec![
            person("p1", "Avery Example", None, &[]),
            person("p2", "Robin Sample", Some("f-robin"), &[]),
            person("p3", "Sam Nobody", None, &[]),
        ];
        let faces = vec![
            face("f-avery", " avery EXAMPLE ", false), // matches p1, ignoring case and spaces
            face("f-robin", "Robin Sample", false),    // already linked
            face("f-unnamed", "", false),              // open
            face("f-stranger", "Someone Else", false), // open
            face("f-hidden", "Sam Nobody", true),      // hidden faces are ignored
        ];
        let (sug, open) = face_suggestions(&people, &faces);
        assert_eq!(sug.len(), 1);
        assert_eq!((sug[0].person.id.as_str(), sug[0].face.id.as_str()), ("p1", "f-avery"));
        assert_eq!(open, 2);
        // Two faces with one name suggest the person once.
        let twice = vec![face("a", "Avery Example", false), face("b", "Avery Example", false)];
        let (sug, open) = face_suggestions(&people, &twice);
        assert_eq!((sug.len(), open), (1, 1));
    }

    #[test]
    fn lists_birthdays_in_the_window_soonest_first() {
        let today = (2026, 12, 11);
        let people = vec![
            person("a", "Theo", None, &[("birthday", "2010-12-18")]),
            person("b", "Rosa", None, &[("birthday", "1950-01-20")]),
            person("c", "Far Away", None, &[("birthday", "1980-06-01")]),
            person("d", "Late Gran", None, &[("birthday", "1930-12-12"), ("death", "2010-01-01")]),
            person("e", "Today Kid", None, &[("birthday", "--12-11")]),
            person("f", "No Birthday", None, &[]),
        ];
        let up = upcoming_birthdays(&people, today, 60);
        let names: Vec<&str> = up.iter().map(|u| u.person.display_name.as_str()).collect();
        assert_eq!(names, ["Today Kid", "Theo", "Rosa"]);
        assert_eq!((up[0].days, up[0].turning), (0, None));
        assert_eq!((up[1].month, up[1].day, up[1].turning), (12, 18, Some(16)));
        // Rosa's next birthday is in January 2027.
        assert_eq!(up[2].turning, Some(77));
    }
}
