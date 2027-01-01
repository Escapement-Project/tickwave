var A="--tickwave-chart-height",D="--tickwave-chart-readout-lines";var M=Math.round(13*1.45*1e4)/1e4,u=":where(tickwave-chart:not(:defined):not([hidden]))";function m(){return`${u} { display: block; }
${u}::before { content: ""; display: block; height: var(${A}, 330px); }
:where(tickwave-chart[readout="below"]:not(:defined):not([hidden]))::after { content: ""; display: block;
  height: calc(var(${D}, 0) * ${M}px); }
`}var p=e=>e;var f=e=>e;var I={"--tickwave-summary-padding":"8px 10px 8px 14px","--tickwave-summary-gap":"2px 12px","--tickwave-summary-border-width":"1px","--tickwave-summary-border-color":"var(--hair, GrayText)","--tickwave-summary-background":"var(--surface, Canvas)","--tickwave-summary-radius":"10px","--tickwave-title-size":"1em","--tickwave-facts-size":"13px","--tickwave-open-button-size":"13px","--tickwave-open-button-padding":"3px 9px","--tickwave-open-button-height":"26px"},P=p("Open in tickwave"),n=e=>`var(${e}, ${I[e]})`,U="color: var(--ink, CanvasText); font-family: var(--font-text, system-ui, sans-serif); font-size: 14px; line-height: 1.4;",w=`display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: ${n("--tickwave-summary-gap")};
  padding: ${n("--tickwave-summary-padding")}; background: ${n("--tickwave-summary-background")};
  border-style: solid; border-width: ${n("--tickwave-summary-border-width")}; border-color: ${n("--tickwave-summary-border-color")};
  border-radius: ${n("--tickwave-summary-radius")};`,x=`grid-row: 1; grid-column: 1; font-weight: 600; overflow-wrap: anywhere; font-size: ${n("--tickwave-title-size")};`,y=`grid-row: 2; grid-column: 1; color: var(--ink-2, GrayText); font-size: ${n("--tickwave-facts-size")}; min-height: 1lh;`,l=`grid-row: 1 / 3; grid-column: 2; box-sizing: border-box; font-size: ${n("--tickwave-open-button-size")}; line-height: 1.2;
  padding: ${n("--tickwave-open-button-padding")}; min-height: ${n("--tickwave-open-button-height")};`,c=["Open","Close"],h="@media (max-width: 640px)",v="grid-column: 1 / 3;",b="grid-row: 3; grid-column: 1 / 3; justify-self: end; margin-top: 4px;",j=`
.summary { flex: none; ${w} }
:host([open]) .summary { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.summary .title { ${x} }
.summary .facts { ${y} }
.summary .actions { position: relative; grid-row: 1 / 3; grid-column: 2; display: flex; flex-wrap: wrap; justify-content: end; gap: 6px; align-items: center; }
.summary .toggle { ${l} }
/* A link that looks like the Open button: its box and its metrics. */
.summary .download, .summary .elsewhere { ${l} display: inline-flex; align-items: center; color: var(--ink, CanvasText); text-decoration: none;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; white-space: nowrap; }
@media (max-width: 340px) { .summary .download, .summary .elsewhere { padding-inline: 7px; } }
.summary .download:hover, .summary .elsewhere:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.summary .toggle::before { content: attr(data-open); }
.summary .toggle::after { content: attr(data-close); }
.summary .toggle::before, .summary .toggle::after { display: block; height: 0; overflow: hidden; visibility: hidden; }
${h} { .summary .title, .summary .facts { ${v} } .summary .actions { ${b} } }
`,k=(e="")=>`:where(tickwave-view${e}:not(:defined):not([hidden]))`,o=k();function $(){let e=f(P),t=n("--tickwave-open-button-padding"),r=(d,a)=>{let g=a.map(O=>`${O}\\200F `).join(""),L=2*(a.length+1)+6*a.length,N=a.length>1?` margin: ${t}; margin-block: 0;`:"";return`${k(d)}::after { content: "${g}${c[0]}\\A ${g}${c[1]}"; white-space: pre;
  display: grid; grid-template-columns: max-content ${L}px; border-style: solid; border-color: transparent;
  border-width: ${t}; border-top-width: 0; border-bottom-width: 0; padding-top: 0; padding-bottom: 0;${N}
  min-height: 0; height: 0; overflow: hidden; }`};return`${o} { ${U}
  ${w} }
${o} > :where([slot="title"]) { ${x} }
${o} > :where([slot="facts"]) { ${y} }
${o}::before, ${o}::after { ${l}
  border: 1px solid transparent; visibility: hidden; }
${o}::before { content: "${c[0]}"; }
${r("",[e])}
${r("[download]",["Download",e])}
${r("[download][annotations]",["Download \u25BE",e])}
${h} { ${o} > :where([slot="title"], [slot="facts"]) { ${v} } ${o}::before, ${o}::after { ${b} } }
`}var _="600px 0px",i=[{file:"tickwave.js",names:["tickwave-view","tickwave-inset","tickwave-ref"]},{file:"tickwave-chart.js",names:["tickwave-chart"]}].map(e=>({...e,selector:e.names.join(", "),state:"waiting"})),E=e=>e.names.every(t=>customElements.get(t));if(!document.querySelector("style[data-tickwave-load]")){let e=document.createElement("style");e.dataset.tickwaveLoad="",e.textContent=$()+m(),document.head.prepend(e)}var s=new IntersectionObserver(e=>{for(let t of e){if(!t.isIntersecting)continue;let r=i.find(d=>t.target.matches(d.selector));r&&F(r)}},{rootMargin:_});function F(e){if(e.state==="waiting"){if(E(e)){S(e);return}e.state="loading",import(new URL(e.file,import.meta.url).href).then(()=>S(e),t=>{e.state="waiting",console.warn(`tickwave: ${e.file} did not load:`,t)})}}function S(e){e.state="loaded";for(let t of document.querySelectorAll(e.selector))s.unobserve(t);i.every(t=>t.state==="loaded")&&(s.disconnect(),R.disconnect())}function T(e){for(let t of i)if(t.state!=="loaded"){e instanceof Element&&e.matches(t.selector)&&s.observe(e);for(let r of e.querySelectorAll(t.selector))s.observe(r)}}var R=new MutationObserver(e=>{for(let t of e)for(let r of t.addedNodes)r instanceof Element&&T(r)});for(let e of i)E(e)&&(e.state="loaded");i.some(e=>e.state!=="loaded")&&(R.observe(document.documentElement,{childList:!0,subtree:!0}),T(document));
//# sourceMappingURL=tickwave-load.js.map
