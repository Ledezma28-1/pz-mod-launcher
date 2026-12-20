local now = getTimestampMs
local NS = 1000000
local SLOW_FRAME_MS = 20
local MAX_SLOW = 50
local BUCKETS = 101

local calls = {}
local frameCost = {}
local histogram = {}
for i = 1, BUCKETS do histogram[i] = 0 end
local slow = {}
local system = {}
local frames = 0
local started = now()
local lastTick = nil
local lastSample = started
local lastWrite = started
local overheadMs = 0

local function storage()
    local ok, s = pcall(getModStorage)
    if ok and s then return s end
    return nil
end

local function readList()
    local s = storage()
    local ok, r
    if s then
        ok, r = pcall(function() return s:reader("pzmm-meter-list.txt") end)
    else
        ok, r = pcall(getFileReader, "pzmm-meter-list.txt", false)
    end
    if not ok or not r then return "" end
    local lines = {}
    local line = r:readLine()
    while line do
        lines[#lines + 1] = line
        line = r:readLine()
    end
    r:close()
    return table.concat(lines, "\n")
end
local launchedWith = readList()
local addTick = Events.OnTick.Add
local addGameStart = Events.OnGameStart.Add
local gameStart = nil
local pausedMs = 0
local PAUSE_MS = 1000

local function entryFor(fn, eventName)
    local okF, file = pcall(getFilenameOfClosure, fn)
    local okL, line = pcall(getFirstLineOfClosure, fn)
    file = okF and file and tostring(file) or "?"
    line = okL and tonumber(line) or 0
    local key = file .. "|" .. eventName .. "|" .. line
    local e = calls[key]
    if not e then
        e = { key = key, file = file, event = eventName, line = line, ns = 0, calls = 0, max_ns = 0 }
        calls[key] = e
    end
    return e
end

local depth = 0
local childMs = {}

local function wrap(fn, eventName)
    local e = entryFor(fn, eventName)
    return function(...)
        local t0 = now()
        depth = depth + 1
        childMs[depth] = 0
        local r1, r2, r3 = fn(...)
        local dt = now() - t0
        local own = dt - (childMs[depth] or 0)
        if own < 0 then own = 0 end
        depth = depth - 1
        if depth > 0 then childMs[depth] = (childMs[depth] or 0) + dt end
        e.ns = e.ns + own * NS
        e.calls = e.calls + 1
        if own * NS > e.max_ns then e.max_ns = own * NS end
        if own > 0 then frameCost[e.key] = (frameCost[e.key] or 0) + own end
        return r1, r2, r3
    end
end

for eventName, ev in pairs(Events) do
    if type(ev) == "table" and type(ev.Add) == "function" and type(ev.Remove) == "function" then
        local add, remove = ev.Add, ev.Remove
        local wrappers = {}
        ev.Add = function(fn, ...)
            if type(fn) ~= "function" then return add(fn, ...) end
            local h = wrappers[fn]
            if not h then
                h = { w = wrap(fn, eventName), n = 0 }
                wrappers[fn] = h
            end
            h.n = h.n + 1
            return add(h.w, ...)
        end
        ev.Remove = function(fn, ...)
            local h = wrappers[fn]
            if not h then return remove(fn, ...) end
            h.n = h.n - 1
            if h.n <= 0 then wrappers[fn] = nil end
            return remove(h.w, ...)
        end
    end
end

local function str(s)
    s = tostring(s):gsub("\\", "\\\\"):gsub("\"", "\\\""):gsub("%c", " ")
    return "\"" .. s .. "\""
end

local function num(n)
    if n ~= n or n == math.huge or n == -math.huge then return "0" end
    if n == math.floor(n) then return string.format("%.0f", n) end
    return string.format("%.3f", n)
end

local function sampleSystem(t)
    local p = { at_s = (t - started) / 1000 }
    local okC, cpu = pcall(getCPUTime)
    if okC and type(cpu) == "number" then p.cpu_ms = cpu end
    local okG, gpu = pcall(getGPUTime)
    if okG and type(gpu) == "number" then p.gpu_ms = gpu end
    local okZ, zombies = pcall(function() return getCell():getZombieList():size() end)
    if okZ and type(zombies) == "number" then p.zombies = zombies end
    system[#system + 1] = p
end

local function write(t)
    local t0 = now()
    local out = {}
    out[#out + 1] = "{\"format\":1,\"meter\":\"lua\",\"resolution_ns\":1000000"
    out[#out + 1] = ",\"elapsed_s\":" .. num((t - started) / 1000)
    out[#out + 1] = ",\"list\":" .. str(launchedWith)
    local h = {}
    for i = 1, BUCKETS do h[i] = num(histogram[i]) end
    local s = {}
    for i, f in ipairs(slow) do
        local top = {}
        for j, k in ipairs(f.top) do top[j] = str(k) end
        s[i] = "{\"at_s\":" .. num(f.at_s) .. ",\"ms\":" .. num(f.ms) .. ",\"top\":[" .. table.concat(top, ",") .. "]}"
    end
    out[#out + 1] = ",\"frames\":{\"count\":" .. num(frames) .. ",\"histogram_ms\":[" .. table.concat(h, ",")
        .. "],\"slow\":[" .. table.concat(s, ",") .. "]}"
    local c = {}
    for _, e in pairs(calls) do
        if e.calls > 0 then
            c[#c + 1] = "{\"file\":" .. str(e.file) .. ",\"event\":" .. str(e.event) .. ",\"line\":" .. num(e.line)
                .. ",\"ns\":" .. num(e.ns) .. ",\"calls\":" .. num(e.calls) .. ",\"max_ns\":" .. num(e.max_ns) .. "}"
        end
    end
    out[#out + 1] = ",\"calls\":[" .. table.concat(c, ",") .. "]"
    local p = {}
    for i, x in ipairs(system) do
        local f = { "\"at_s\":" .. num(x.at_s) }
        if x.cpu_ms then f[#f + 1] = "\"cpu_ms\":" .. num(x.cpu_ms) end
        if x.gpu_ms then f[#f + 1] = "\"gpu_ms\":" .. num(x.gpu_ms) end
        if x.zombies then f[#f + 1] = "\"zombies\":" .. num(x.zombies) end
        p[i] = "{" .. table.concat(f, ",") .. "}"
    end
    out[#out + 1] = ",\"load\":[],\"system\":[" .. table.concat(p, ",") .. "],\"before\":[]"
    if gameStart then out[#out + 1] = ",\"game_start_s\":" .. num(gameStart) end
    out[#out + 1] = ",\"paused_s\":" .. num(pausedMs / 1000)
    out[#out + 1] = ",\"overhead_ns\":" .. num(overheadMs * NS) .. "}\n"
    local s = storage()
    local ok, w
    if s then
        ok, w = pcall(function() return s:writer("pzmm-meter.json") end)
    else
        ok, w = pcall(getFileWriter, "pzmm-meter.json", true, false)
    end
    if ok and w then
        w:write(table.concat(out))
        w:close()
    end
    overheadMs = overheadMs + (now() - t0)
end

addGameStart(function()
    gameStart = (now() - started) / 1000
    for _, e in pairs(calls) do
        e.ns, e.calls, e.max_ns = 0, 0, 0
    end
    for i = 1, BUCKETS do histogram[i] = 0 end
    slow = {}
    frames = 0
    pausedMs = 0
    lastTick = nil
end)

addTick(function()
    local t = now()
    depth = 0
    if lastTick and t - lastTick > PAUSE_MS then
        pausedMs = pausedMs + (t - lastTick)
        lastTick = nil
    end
    if lastTick then
        local dt = t - lastTick
        frames = frames + 1
        local b = math.min(math.floor(dt), BUCKETS - 1) + 1
        histogram[b] = histogram[b] + 1
        if dt >= SLOW_FRAME_MS then
            local min = nil
            if #slow >= MAX_SLOW then
                min = 1
                for i = 2, #slow do if slow[i].ms < slow[min].ms then min = i end end
            end
            if not min or dt > slow[min].ms then
                local ranked = {}
                for k, ms in pairs(frameCost) do ranked[#ranked + 1] = { k = k, ms = ms } end
                table.sort(ranked, function(a, b2) return a.ms > b2.ms end)
                local top = {}
                for i = 1, math.min(3, #ranked) do top[i] = ranked[i].k end
                slow[min or (#slow + 1)] = { at_s = (t - started) / 1000, ms = dt, top = top }
            end
        end
    end
    for k in pairs(frameCost) do frameCost[k] = nil end
    if t - lastSample >= 1000 then
        lastSample = t
        sampleSystem(t)
        if #system > 3600 then table.remove(system, 1) end
    end
    if t - lastWrite >= 5000 then
        lastWrite = t
        write(t)
    end
    lastTick = now()
end)
