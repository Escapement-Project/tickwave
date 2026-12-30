var R="--tickwave-chart-height",A="--tickwave-chart-readout-lines";var U=Math.round(13*1.45*1e4)/1e4,p=":where(tickwave-chart:not(:defined):not([hidden]))";function u(){return`${p} { display: block; }
${p}::before { content: ""; display: block; height: var(${R}, 330px); }
:where(tickwave-chart[readout="below"]:not(:defined):not([hidden]))::after { content: ""; display: block;
  height: calc(var(${A}, 0) * ${U}px); }
`}var I={"--tickwave-summary-padding":"8px 10px 8px 14px","--tickwave-summary-gap":"2px 12px","--tickwave-summary-border-width":"1px","--tickwave-summary-border-color":"var(--hair, GrayText)","--tickwave-summary-background":"var(--surface, Canvas)","--tickwave-summary-radius":"10px","--tickwave-title-size":"1em","--tickwave-facts-size":"13px","--tickwave-open-button-size":"13px","--tickwave-open-button-padding":"3px 9px","--tickwave-open-button-height":"26px"},c="Open in tickwave",o=e=>`var(${e}, ${I[e]})`,L="color: var(--ink, CanvasText); font-family: var(--font-text, system-ui, sans-serif); font-size: 14px; line-height: 1.4;",w=`display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: ${o("--tickwave-summary-gap")};
  padding: ${o("--tickwave-summary-padding")}; background: ${o("--tickwave-summary-background")};
  border-style: solid; border-width: ${o("--tickwave-summary-border-width")}; border-color: ${o("--tickwave-summary-border-color")};
  border-radius: ${o("--tickwave-summary-radius")};`,f=`grid-row: 1; grid-column: 1; font-weight: 600; overflow-wrap: anywhere; font-size: ${o("--tickwave-title-size")};`,h=`grid-row: 2; grid-column: 1; color: var(--ink-2, GrayText); font-size: ${o("--tickwave-facts-size")}; min-height: 1lh;`,l=`grid-row: 1 / 3; grid-column: 2; box-sizing: border-box; font-size: ${o("--tickwave-open-button-size")}; line-height: 1.2;
  padding: ${o("--tickwave-open-button-padding")}; min-height: ${o("--tickwave-open-button-height")};`,i=["Open","Close"],g="@media (max-width: 640px)",v="grid-column: 1 / 3;",y="grid-row: 3; grid-column: 1 / 3; justify-self: end; margin-top: 4px;",z=`
.summary { flex: none; ${w} }
:host([open]) .summary { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.summary .title { ${f} }
.summary .facts { ${h} }
.summary .actions { position: relative; grid-row: 1 / 3; grid-column: 2; display: flex; flex-wrap: wrap; justify-content: end; gap: 6px; align-items: center; }
.summary .toggle { ${l} }
/* A link that looks like the Open button: its box and its metrics. */
.summary .download, .summary .elsewhere { ${l} display: inline-flex; align-items: center; color: var(--ink, CanvasText); text-decoration: none;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; white-space: nowrap; }
@media (max-width: 340px) { .summary .download, .summary .elsewhere { padding-inline: 7px; } }
.summary .download:hover, .summary .elsewhere:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.summary .toggle::before { content: "${i[0]}"; }
.summary .toggle::after { content: "${i[1]}"; }
.summary .toggle::before, .summary .toggle::after { display: block; height: 0; overflow: hidden; visibility: hidden; }
${g} { .summary .title, .summary .facts { ${v} } .summary .actions { ${y} } }
`,$=(e="")=>`:where(tickwave-view${e}:not(:defined):not([hidden]))`,n=$();function b(){let e=o("--tickwave-open-button-padding"),t=(r,a,D)=>{let m=a.map(S=>`${S}\\200F `).join(""),O=2*(a.length+1)+6*a.length;return`${$(r)}::after { content: "${m}${i[0]}\\A ${m}${i[1]}"; white-space: pre;
  display: grid; grid-template-columns: max-content ${O}px; border-style: solid; border-color: transparent;
  border-width: ${e}; ${D}border-top-width: 0; border-bottom-width: 0; padding-top: 0; padding-bottom: 0;
  min-height: 0; height: 0; overflow: hidden; }`};return`${n} { ${L}
  ${w} }
${n} > :where([slot="title"]) { ${f} }
${n} > :where([slot="facts"]) { ${h} }
${n}::before, ${n}::after { ${l}
  border: 1px solid transparent; visibility: hidden; }
${n}::before { content: "${i[0]}"; }
${n}::after { content: "${i[1]}"; }
${t("[download]",["Download"],"")}
${t("[download][annotations]",["Download \u25BE"],"")}
${t("[open]",[c],"")}
${t("[open][download]",["Download",c],"")}
${t("[open][download][annotations]",["Download \u25BE",c],"")}
${g} { ${n} > :where([slot="title"], [slot="facts"]) { ${v} } ${n}::before, ${n}::after { ${y} } }
`}var _="600px 0px",s=[{file:"tickwave.js",names:["tickwave-view","tickwave-inset","tickwave-ref"]},{file:"tickwave-chart.js",names:["tickwave-chart"]}].map(e=>({...e,selector:e.names.join(", "),state:"waiting"})),k=e=>e.names.every(t=>customElements.get(t));if(!document.querySelector("style[data-tickwave-load]")){let e=document.createElement("style");e.dataset.tickwaveLoad="",e.textContent=b()+u(),document.head.prepend(e)}var d=new IntersectionObserver(e=>{for(let t of e){if(!t.isIntersecting)continue;let r=s.find(a=>t.target.matches(a.selector));r&&N(r)}},{rootMargin:_});function N(e){if(e.state==="waiting"){if(k(e)){x(e);return}e.state="loading",import(new URL(e.file,import.meta.url).href).then(()=>x(e),t=>{e.state="waiting",console.warn(`tickwave: ${e.file} did not load:`,t)})}}function x(e){e.state="loaded";for(let t of document.querySelectorAll(e.selector))d.unobserve(t);s.every(t=>t.state==="loaded")&&(d.disconnect(),T.disconnect())}function E(e){for(let t of s)if(t.state!=="loaded"){e instanceof Element&&e.matches(t.selector)&&d.observe(e);for(let r of e.querySelectorAll(t.selector))d.observe(r)}}var T=new MutationObserver(e=>{for(let t of e)for(let r of t.addedNodes)r instanceof Element&&E(r)});for(let e of s)k(e)&&(e.state="loaded");s.some(e=>e.state!=="loaded")&&(T.observe(document.documentElement,{childList:!0,subtree:!0}),E(document));
//# sourceMappingURL=tickwave-load.js.map
