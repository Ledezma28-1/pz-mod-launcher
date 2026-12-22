local now = getTimestampMs
local NS = 1000000
local SLOW_FRAME_MS = 20
local MAX_SLOW = 50
local SLOW_COSTS = 12
local BUCKETS = 101
local MAX_POINTS = 600
local PER_FRAME = 25

local calls = {}
local order = {}
local touched = {}
local histogram = {}
for i = 1, BUCKETS do histogram[i] = 0 end
local slow = {}
local points = {}
local sampleEvery = 1000
local frames, framesMs, maxFrameMs = 0, 0, 0
local started = now()
local lastFrame = nil
local lastSample = started
local lastWrite = started
local writeMs, wrapped, perCallMs = 0, 0, 0
local gameStart = nil
local pausedMs = 0
local ticked, paused = false, false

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
local addFrame = Events.OnTickEvenPaused.Add
local addTick = Events.OnTick.Add
local addGameStart = Events.OnGameStart.Add

local function str(s)
    s = tostring(s):gsub("\\", "\\\\"):gsub("\"", "\\\""):gsub("%c", " ")
    return "\"" .. s .. "\""
end

local function num(n)
    if n ~= n or n == math.huge or n == -math.huge then return "0" end
    if n == math.floor(n) then return string.format("%.0f", n) end
    return string.format("%.3f", n)
end

local function entryFor(fn, eventName, label)
    local okF, file = pcall(getFilenameOfClosure, fn)
    local okL, line = pcall(getFirstLineOfClosure, fn)
    file = okF and file and tostring(file) or "?"
    line = okL and tonumber(line) or 0
    local key = file .. "|" .. eventName .. "|" .. line
    local e = calls[key]
    if not e then
        local head = "{\"file\":" .. str(file) .. ",\"event\":" .. str(eventName) .. ",\"line\":" .. num(line)
        if label then head = head .. ",\"fn\":" .. str(label) end
        e = { key = key, head = head, ns = 0, calls = 0, max_ns = 0, errors = 0, frame = 0 }
        calls[key] = e
        order[#order + 1] = e
    end
    return e
end

local depth = 0
local entries, startMs, childMs, heights = {}, {}, {}, {}
local thread = nil

local function height()
    local c = getCurrentCoroutine()
    return getCallframeTop(c), c
end
if not pcall(height) then height = function() return 0, nil end end

local function close(failed)
    local e = entries[depth]
    local dt = now() - startMs[depth]
    local own = dt - childMs[depth]
    if own < 0 then own = 0 end
    depth = depth - 1
    if depth > 0 then childMs[depth] = childMs[depth] + dt end
    wrapped = wrapped + 1
    if paused then return end
    e.calls = e.calls + 1
    if failed then e.errors = e.errors + 1 end
    if own > 0 then
        e.ns = e.ns + own * NS
        if own * NS > e.max_ns then e.max_ns = own * NS end
        if e.frame == 0 then touched[#touched + 1] = e end
        e.frame = e.frame + own
    end
end

local function closeFailed(h, c)
    while depth > 0 and h > 0 and c == thread and heights[depth] >= h do close(true) end
end

local function wrap(fn, e)
    return function(...)
        local h, c = height()
        closeFailed(h, c)
        depth = depth + 1
        local d = depth
        entries[d], childMs[d], heights[d], thread = e, 0, h, c
        startMs[d] = now()
        local r1, r2, r3 = fn(...)
        while depth > d do close(true) end
        if depth == d then close(false) end
        return r1, r2, r3
    end
end

local function seal()
    closeFailed(height())
end

local hooked = {}
local function hookEvent(eventName, ev)
    if hooked[eventName] or type(ev) ~= "table" or type(ev.Add) ~= "function" or type(ev.Remove) ~= "function" then return end
    hooked[eventName] = true
    local add, remove = ev.Add, ev.Remove
    local wrappers = {}
    ev.Add = function(fn, ...)
        if type(fn) ~= "function" then return add(fn, ...) end
        local h = wrappers[fn]
        if not h then
            h = { w = wrap(fn, entryFor(fn, eventName)), n = 0 }
            wrappers[fn] = h
        end
        h.n = h.n + 1
        remove(seal)
        add(h.w, ...)
        add(seal)
    end
    ev.Remove = function(fn, ...)
        local h = wrappers[fn]
        if not h then return remove(fn, ...) end
        h.n = h.n - 1
        if h.n <= 0 then wrappers[fn] = nil end
        return remove(h.w, ...)
    end
end
for eventName, ev in pairs(Events) do hookEvent(eventName, ev) end

pcall(function()
    local addEvent = LuaEventManager.AddEvent
    LuaEventManager.AddEvent = function(eventName, ...)
        local r = addEvent(eventName, ...)
        hookEvent(eventName, Events[eventName])
        return r
    end
end)

local CALLED = {}
for name in string.gmatch("prerender render update onMouseMove onMouseMoveOutside onMouseDown onMouseDownOutside "
    .. "onMouseUp onMouseUpOutside onRightMouseDown onRightMouseUp onMouseWheel onResize "
    .. "isKeyConsumed onKeyPress onKeyRepeat onKeyRelease "
    .. "isValid waitToStart start stop perform complete animEvent", "%a+") do CALLED[name] = true end

local function gameFolder()
    local ok, file = pcall(function() return tostring(getFilenameOfClosure(ISUIElement.update)) end)
    if not ok then return nil end
    return string.match(file, "^(.*[/\\]media[/\\]lua[/\\])client[/\\]ISUI[/\\]ISUIElement%.lua$")
end

local function hookClasses()
    local seen = {}
    local game = gameFolder()
    local function gameOwn(fn)
        local ok, file = pcall(getFilenameOfClosure, fn)
        return game and ok and file and string.sub(tostring(file), 1, #game) == game
    end
    for _, class in pairs(_G) do
        local ok, kind = pcall(function() return type(class) == "table" and not seen[class] and class.Type end)
        if ok and type(kind) == "string" then
            seen[class] = true
            local own = {}
            for name, fn in pairs(class) do
                if CALLED[name] and type(fn) == "function" and not gameOwn(fn) then own[name] = fn end
            end
            for name, fn in pairs(own) do class[name] = wrap(fn, entryFor(fn, "", kind .. ":" .. name)) end
        end
    end
end

local function sampleSystem(t)
    local p = "{\"at_s\":" .. num((t - started) / 1000)
    local okC, cpu = pcall(getCPUTime)
    if okC and type(cpu) == "number" then p = p .. ",\"cpu_ms\":" .. num(cpu) end
    local okG, gpu = pcall(getGPUTime)
    if okG and type(gpu) == "number" then p = p .. ",\"gpu_ms\":" .. num(gpu) end
    local okZ, zombies = pcall(function() return getCell():getZombieList():size() end)
    if okZ and type(zombies) == "number" then p = p .. ",\"zombies\":" .. num(zombies) end
    points[#points + 1] = p .. "}"
    if #points >= MAX_POINTS then
        local half = {}
        for i = 1, #points, 2 do half[#half + 1] = points[i] end
        points = half
        sampleEvery = sampleEvery * 2
    end
end

local function finishReport(functions, t)
    local out = {}
    out[#out + 1] = "{\"format\":1,\"meter\":\"lua\",\"resolution_ns\":1000000"
    out[#out + 1] = ",\"elapsed_s\":" .. num((t - started) / 1000)
    out[#out + 1] = ",\"list\":" .. str(launchedWith)
    local h = {}
    for i = 1, BUCKETS do h[i] = num(histogram[i]) end
    local s = {}
    for i, f in ipairs(slow) do s[i] = f.text end
    out[#out + 1] = ",\"frames\":{\"count\":" .. num(frames) .. ",\"sum_ms\":" .. num(framesMs)
        .. ",\"max_ms\":" .. num(maxFrameMs) .. ",\"histogram_ms\":[" .. table.concat(h, ",")
        .. "],\"slow\":[" .. table.concat(s, ",") .. "]}"
    out[#out + 1] = ",\"calls\":[" .. table.concat(functions, ",") .. "]"
    out[#out + 1] = ",\"load\":[],\"system\":[" .. table.concat(points, ",") .. "],\"before\":[]"
    if gameStart then out[#out + 1] = ",\"game_start_s\":" .. num(gameStart) end
    out[#out + 1] = ",\"paused_s\":" .. num(pausedMs / 1000)
    out[#out + 1] = ",\"overhead_ns\":" .. num((writeMs + wrapped * perCallMs) * NS) .. "}\n"
    local store = storage()
    local ok, w
    if store then
        ok, w = pcall(function() return store:writer("pzmm-meter.json") end)
    else
        ok, w = pcall(getFileWriter, "pzmm-meter.json", true, false)
    end
    if ok and w then
        w:write(table.concat(out))
        w:close()
    end
end

local job = nil
local function reportStep(t)
    local t0 = now()
    for _ = 1, PER_FRAME do
        local e = order[job.i]
        if not e then break end
        job.i = job.i + 1
        if e.calls > 0 then
            job.functions[#job.functions + 1] = e.head .. ",\"ns\":" .. num(e.ns) .. ",\"calls\":" .. num(e.calls)
                .. ",\"max_ns\":" .. num(e.max_ns) .. ",\"errors\":" .. num(e.errors) .. "}"
        end
    end
    if job.i > #order then
        finishReport(job.functions, t)
        job = nil
    end
    writeMs = writeMs + (now() - t0)
end

local function calibrate()
    local e = { ns = 0, calls = 0, max_ns = 0, errors = 0, frame = 0 }
    local bare = function() end
    local w = wrap(bare, e)
    local n = 5000
    local t0 = now()
    for _ = 1, n do bare() end
    local t1 = now()
    for _ = 1, n do w() end
    perCallMs = math.max(0, (now() - t1) - (t1 - t0)) / n
end

addGameStart(function()
    gameStart = (now() - started) / 1000
    for _, e in ipairs(order) do e.ns, e.calls, e.max_ns, e.errors, e.frame = 0, 0, 0, 0, 0 end
    for i = 1, BUCKETS do histogram[i] = 0 end
    touched, slow, job = {}, {}, nil
    frames, framesMs, maxFrameMs = 0, 0, 0
    pausedMs, writeMs, wrapped = 0, 0, 0
    lastFrame = nil
end)

addTick(function()
    ticked, paused = true, false
end)

local function keepSlow(t, dt)
    local at = #slow + 1
    if at > MAX_SLOW then
        at = 1
        for i = 2, #slow do if slow[i].ms < slow[at].ms then at = i end end
        if dt <= slow[at].ms then return end
    end
    table.sort(touched, function(a, b) return a.frame > b.frame end)
    local lua, costs = 0, {}
    for i, e in ipairs(touched) do
        lua = lua + e.frame
        if i <= SLOW_COSTS then costs[i] = "{\"key\":" .. str(e.key) .. ",\"ms\":" .. num(e.frame) .. "}" end
    end
    slow[at] = { ms = dt, text = "{\"at_s\":" .. num((t - started) / 1000) .. ",\"ms\":" .. num(dt)
        .. ",\"lua_ms\":" .. num(lua) .. ",\"costs\":[" .. table.concat(costs, ",") .. "]}" }
end

local ready = false
addFrame(function()
    closeFailed(height())
    depth = 0
    if gameStart and not ready then
        ready = true
        hookClasses()
        calibrate()
        wrapped = 0
    end
    local t = now()
    if lastFrame then
        local dt = t - lastFrame
        paused = not ticked
        if paused then
            pausedMs = pausedMs + dt
        else
            frames = frames + 1
            framesMs = framesMs + dt
            if dt > maxFrameMs then maxFrameMs = dt end
            local b = math.min(math.floor(dt), BUCKETS - 1) + 1
            histogram[b] = histogram[b] + 1
            if dt >= SLOW_FRAME_MS then keepSlow(t, dt) end
        end
    end
    ticked = false
    for i = #touched, 1, -1 do
        touched[i].frame = 0
        touched[i] = nil
    end
    lastFrame = t
    if t - lastSample >= sampleEvery then
        lastSample = t
        sampleSystem(t)
    end
    if not job and t - lastWrite >= 5000 then
        lastWrite = t
        job = { i = 1, functions = {} }
    end
    if job then reportStep(t) end
end)
