// Portable reduction of one folder. Feed it one row per chat after thread
// aggregation and visibility filters. For Discussions use one row per thread.
// Run with Node.js to verify the examples, or import tally from another client.
export function tally(rows, {messages=false, direct_red=true, muted=false, muted_at=true}={}) {
  const important = new Set(), regular = new Set(), mentions = new Set(), chats = new Set()
  let red=0, blue=0, tags=0, total=0
  for (const row of rows) {
    if (chats.has(row.id)) continue
    const n=Math.max(row.unread,0)
    const at=row.muted && !muted_at ? 0 : Math.max(0,Math.min(row.explicit,n))
    const other=row.muted && !muted ? 0 : n-at
    if (at+other===0) continue
    chats.add(row.id)
    const personal=row.type==='D' && direct_red
    if (at>0) mentions.add(row.id)
    if (personal || at>0) important.add(row.id)
    if (!personal && other>0) regular.add(row.id)
    red+=at+(personal?other:0)
    if (!personal) blue+=other
    tags+=at
    total+=at+other
  }
  return messages ? {red,blue,total,tags}
    : {red:important.size,blue:regular.size,total:chats.size,tags:mentions.size}
}

if (typeof process!=='undefined' && process.versions?.node && process.argv[1]) {
  const {pathToFileURL}=await import('node:url')
  if (import.meta.url===pathToFileURL(process.argv[1]).href) {
    const {readFileSync}=await import('node:fs')
    const {deepStrictEqual}=await import('node:assert')
    const cases=JSON.parse(readFileSync(new URL('./NOTIFICATIONS.cases.json',import.meta.url),'utf8'))
    for (const c of cases) deepStrictEqual(tally(c.rows,c.options),c.expected,c.name)
    console.log(cases.length+' cases passed')
  }
}
