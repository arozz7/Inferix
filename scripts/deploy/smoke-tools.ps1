# smoke-tools.ps1 - Check tool calls, tool results and a file write through Inferix.
#
# Runs against a server that is already running, on both APIs, streamed and not.
# In each case the model reads a file with a tool, explains it, then saves a
# corrected copy with a second tool. The file is in a new temporary folder; a path
# chosen by the model is never opened.
#
#   powershell -ExecutionPolicy Bypass -File scripts/deploy/smoke-tools.ps1
#   ... smoke-tools.ps1 -Model Inkling-2-Mini    # switch to this model first
#
# Exit code 0 means every case passed.
[CmdletBinding()]
param(
    [string]$BaseUrl = "http://127.0.0.1:7432",
    # A model name from the config. "local" uses the loaded model.
    [string]$Model = "local",
    [int]$MaxTokens = 4000,
    # Longest wait for one reply, or for a model to load.
    [int]$TimeoutSec = 1800,
    # Tries per case, because model output varies. Retries are reported.
    [ValidateRange(1, 5)]
    [int]$Attempts = 2
)

Set-StrictMode -Version 1.0
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$BuggyCode = "pub fn add(a: i32, b: i32) -> i32 {`n    a - b`n}`n"
$ReadRequest = "Use the read_file tool to open src/lib.rs, then say what the add function returns."
$FixRequest = "Fix the bug so add returns the sum, and save the whole corrected file with the write_file tool."
$MaxRepliesPerRequest = 4

$Tools = @(
    @{ Name = "read_file"; Description = "Read a text file from the project."; Keys = @("path") }
    @{ Name = "write_file"; Description = "Create or overwrite a text file."; Keys = @("path", "content") }
)

function Get-ToolSchema($Tool) {
    $properties = @{}
    foreach ($key in $Tool.Keys) { $properties[$key] = @{ type = "string" } }
    @{ type = "object"; required = @($Tool.Keys); properties = $properties }
}

# --- HTTP ---------------------------------------------------------------------

# POST a JSON body and return the reply as text. Waits while Inferix answers 503,
# which it does while it loads or switches models.
function Invoke-Api([string]$Path, [hashtable]$Body) {
    $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $Body -Depth 20 -Compress))
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ($true) {
        try {
            $reply = Invoke-WebRequest -UseBasicParsing -Method Post -Uri "$BaseUrl$Path" `
                -ContentType "application/json; charset=utf-8" -Body $bytes -TimeoutSec $TimeoutSec
            # Decoded here: without a charset, .Content would not be read as UTF-8.
            return [Text.Encoding]::UTF8.GetString($reply.RawContentStream.ToArray())
        } catch {
            $status = 0
            if ($_.Exception.Response) { $status = [int]$_.Exception.Response.StatusCode }
            if ($status -ne 503 -or (Get-Date) -ge $deadline) {
                throw "HTTP $status from ${Path}: $($_.Exception.Message) $($_.ErrorDetails.Message)"
            }
            Start-Sleep -Seconds 3
        }
    }
}

# The JSON events of a server-sent-event stream. Fails on an error event.
function Get-StreamEvents([string]$Raw) {
    foreach ($line in $Raw -split "`r?`n") {
        if (-not $line.StartsWith("data: ") -or $line -eq "data: [DONE]") { continue }
        $item = ConvertFrom-Json $line.Substring(6)
        if ($item.error) { throw "error in the stream: $($item.error.message)" }
        $item
    }
}

# --- Conversation -------------------------------------------------------------
# A history is a list of turns: user (Text), assistant (Text, Calls) and
# tool (Results). Each API converts it to its own message form.

function New-Call([string]$Id, [string]$Name, [string]$Arguments) {
    [pscustomobject]@{ Id = $Id; Name = $Name; Arguments = $Arguments }
}

function New-Reply([string]$Text, [object[]]$Calls, [string]$Finish) {
    [pscustomobject]@{ Text = $Text; Calls = @($Calls); Finish = $Finish }
}

# --- OpenAI API ---------------------------------------------------------------

function ConvertTo-OpenAiMessages([object[]]$History) {
    foreach ($turn in $History) {
        switch ($turn.Role) {
            "user" { @{ role = "user"; content = $turn.Text } }
            "assistant" {
                $message = @{ role = "assistant"; content = $null }
                if ($turn.Text) { $message.content = $turn.Text }
                if ($turn.Calls.Count) {
                    $message.tool_calls = @($turn.Calls | ForEach-Object {
                            @{ id = $_.Id; type = "function"
                                function = @{ name = $_.Name; arguments = $_.Arguments } }
                        })
                }
                $message
            }
            "tool" {
                foreach ($result in $turn.Results) {
                    @{ role = "tool"; tool_call_id = $result.Id; content = $result.Content }
                }
            }
        }
    }
}

function Get-OpenAiTools {
    foreach ($tool in $Tools) {
        @{ type = "function"; function = @{ name = $tool.Name
                description = $tool.Description; parameters = (Get-ToolSchema $tool) } }
    }
}

function Read-OpenAiReply([string]$Raw, [bool]$Stream) {
    if (-not $Stream) {
        $choice = (ConvertFrom-Json $Raw).choices[0]
        $calls = foreach ($call in $choice.message.tool_calls) {
            if ($call) { New-Call $call.id $call.function.name $call.function.arguments }
        }
        return New-Reply $choice.message.content @($calls) $choice.finish_reason
    }
    if (($Raw -split "`r?`n") -notcontains "data: [DONE]") { throw "the stream ended without [DONE]" }
    $text = ""
    $finish = ""
    $calls = [ordered]@{}
    foreach ($item in Get-StreamEvents $Raw) {
        foreach ($choice in $item.choices) {
            if (-not $choice) { continue }
            $text += [string]$choice.delta.content
            if ($choice.finish_reason) { $finish = $choice.finish_reason }
            foreach ($part in $choice.delta.tool_calls) {
                if (-not $part) { continue }
                $key = "$($part.index)"
                if (-not $calls.Contains($key)) { $calls[$key] = New-Call "" "" "" }
                if ($part.id) { $calls[$key].Id = $part.id }
                $calls[$key].Name += [string]$part.function.name
                $calls[$key].Arguments += [string]$part.function.arguments
            }
        }
    }
    New-Reply $text @($calls.Values) $finish
}

# --- Anthropic API ------------------------------------------------------------

function ConvertTo-AnthropicMessages([object[]]$History) {
    foreach ($turn in $History) {
        switch ($turn.Role) {
            "user" { @{ role = "user"; content = $turn.Text } }
            "assistant" {
                $blocks = @()
                if ($turn.Text) { $blocks += @{ type = "text"; text = $turn.Text } }
                foreach ($call in $turn.Calls) {
                    $blocks += @{ type = "tool_use"; id = $call.Id; name = $call.Name
                        input = (ConvertFrom-Json $call.Arguments) }
                }
                @{ role = "assistant"; content = @($blocks) }
            }
            "tool" {
                @{ role = "user"; content = @($turn.Results | ForEach-Object {
                            @{ type = "tool_result"; tool_use_id = $_.Id; content = $_.Content }
                        }) }
            }
        }
    }
}

function Get-AnthropicTools {
    foreach ($tool in $Tools) {
        @{ name = $tool.Name; description = $tool.Description
            input_schema = (Get-ToolSchema $tool) }
    }
}

function Read-AnthropicReply([string]$Raw, [bool]$Stream) {
    $text = ""
    if (-not $Stream) {
        $message = ConvertFrom-Json $Raw
        $calls = foreach ($block in $message.content) {
            if ($block.type -eq "text") { $text += $block.text }
            if ($block.type -eq "tool_use") {
                New-Call $block.id $block.name (ConvertTo-Json $block.input -Depth 20 -Compress)
            }
        }
        return New-Reply $text @($calls) $message.stop_reason
    }
    $finish = ""
    $stopped = $false
    $calls = [ordered]@{}
    foreach ($item in Get-StreamEvents $Raw) {
        $key = "$($item.index)"
        switch ($item.type) {
            "content_block_start" {
                $block = $item.content_block
                if ($block.type -eq "tool_use") { $calls[$key] = New-Call $block.id $block.name "" }
            }
            "content_block_delta" {
                if ($item.delta.type -eq "text_delta") { $text += $item.delta.text }
                if ($item.delta.type -eq "input_json_delta") {
                    $calls[$key].Arguments += $item.delta.partial_json
                }
            }
            "message_delta" { $finish = $item.delta.stop_reason }
            "message_stop" { $stopped = $true }
        }
    }
    if (-not $stopped) { throw "the stream ended without message_stop" }
    New-Reply $text @($calls.Values) $finish
}

# --- One case -----------------------------------------------------------------

$Apis = [ordered]@{
    openai    = @{ Path = "/v1/chat/completions"; ToolStop = "tool_calls"; EndStop = "stop" }
    anthropic = @{ Path = "/v1/messages"; ToolStop = "tool_use"; EndStop = "end_turn" }
}

# Ask for the next assistant reply.
function Invoke-Turn([string]$Api, [bool]$Stream, [double]$Temperature, [object[]]$History) {
    $body = @{ model = $Model; stream = $Stream; temperature = $Temperature; max_tokens = $MaxTokens }
    if ($Api -eq "openai") {
        $body.messages = @(ConvertTo-OpenAiMessages $History)
        $body.tools = @(Get-OpenAiTools)
    } else {
        $body.messages = @(ConvertTo-AnthropicMessages $History)
        $body.tools = @(Get-AnthropicTools)
    }
    $raw = Invoke-Api $Apis[$Api].Path $body
    if ($Api -eq "openai") { Read-OpenAiReply $raw $Stream } else { Read-AnthropicReply $raw $Stream }
}

# Carry out one tool call on $File and return the tool result.
function Invoke-Tool($Call, [string]$File) {
    $arguments = ConvertFrom-Json $Call.Arguments
    if ($arguments.path -notmatch "lib\.rs$") {
        throw "$($Call.Name) asked for the path '$($arguments.path)'"
    }
    switch ($Call.Name) {
        "read_file" { return [IO.File]::ReadAllText($File) }
        "write_file" {
            if ($arguments.content -isnot [string]) { throw "write_file sent no text content" }
            [IO.File]::WriteAllText($File, $arguments.content)
            return "Saved."
        }
        default { throw "unknown tool '$($Call.Name)'" }
    }
}

# Answer tool calls until the model replies without one.
function Invoke-Request([string]$Api, [bool]$Stream, [double]$Temperature, [object[]]$History, [string]$File) {
    $used = @()
    for ($count = 0; $count -lt $MaxRepliesPerRequest; $count++) {
        $reply = Invoke-Turn $Api $Stream $Temperature $History
        if ($reply.Text -match "<tool_call>|<function=") { throw "tool call markup appeared in the text" }
        $expected = if ($reply.Calls.Count) { $Apis[$Api].ToolStop } else { $Apis[$Api].EndStop }
        if ($reply.Finish -ne $expected) {
            throw "stop reason '$($reply.Finish)', expected '$expected'"
        }
        $History += @{ Role = "assistant"; Text = $reply.Text; Calls = $reply.Calls }
        if (-not $reply.Calls.Count) {
            return @{ History = $History; Answer = $reply.Text; Used = $used }
        }
        $results = @(foreach ($call in $reply.Calls) {
                @{ Id = $call.Id; Content = (Invoke-Tool $call $File) }
                $used += $call.Name
            })
        $History += @{ Role = "tool"; Results = $results }
    }
    throw "still calling tools after $MaxRepliesPerRequest replies"
}

# Read, explain, then fix and save. Throws with the reason on failure.
function Test-ToolSession([string]$Api, [bool]$Stream, [double]$Temperature) {
    $folder = Join-Path ([IO.Path]::GetTempPath()) ("inferix-smoke-" + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $folder | Out-Null
    try {
        $file = Join-Path $folder "lib.rs"
        [IO.File]::WriteAllText($file, $BuggyCode)

        $read = Invoke-Request $Api $Stream $Temperature @(@{ Role = "user"; Text = $ReadRequest }) $file
        if ($read.Used -notcontains "read_file") { throw "no read_file call; reply: $($read.Answer)" }
        if ($read.Answer -notmatch "a - b|subtract|differen|minus") {
            throw "the answer does not use the file: $($read.Answer)"
        }

        $history = $read.History + @{ Role = "user"; Text = $FixRequest }
        $fix = Invoke-Request $Api $Stream $Temperature $history $file
        if ($fix.Used -notcontains "write_file") { throw "no write_file call; reply: $($fix.Answer)" }
        if ([IO.File]::ReadAllText($file) -notmatch "a \+ b") { throw "the saved file is not fixed" }
    } finally {
        Remove-Item -LiteralPath $folder -Recurse -Force
    }
}

# --- Run ----------------------------------------------------------------------

function Get-LoadedModel { (Invoke-RestMethod -Uri "$BaseUrl/health" -TimeoutSec 30).backend.model }

if ($Model -ne "local") {
    # A request that names another model makes Inferix switch to it.
    Invoke-Api $Apis.openai.Path @{ model = $Model; max_tokens = 1
        messages = @(@{ role = "user"; content = "Hi" }) } | Out-Null
}
$loaded = Get-LoadedModel
if ($Model -ne "local" -and $loaded.IndexOf($Model, [StringComparison]::OrdinalIgnoreCase) -lt 0) {
    Write-Host "FAIL: asked for '$Model' but '$loaded' is loaded. Inferix refuses to switch" -ForegroundColor Red
    Write-Host "      until the current model has been idle for model_idle_timeout_secs."
    exit 1
}
Write-Host "Tool checks against $BaseUrl, model $loaded"

$failed = 0
foreach ($api in $Apis.Keys) {
    foreach ($stream in $false, $true) {
        $name = "$api, " + $(if ($stream) { "streamed" } else { "not streamed" })
        $reasons = @()
        $started = Get-Date
        for ($attempt = 1; $attempt -le $Attempts; $attempt++) {
            # Most repeatable first; a retry samples differently.
            $temperature = if ($attempt -eq 1) { 0 } else { 0.7 }
            try {
                Test-ToolSession $api $stream $temperature
                break
            } catch {
                $reasons += "attempt ${attempt}: $($_.Exception.Message)"
            }
        }
        $seconds = [int]((Get-Date) - $started).TotalSeconds
        if ($reasons.Count -lt $Attempts) {
            Write-Host "PASS  $name (${seconds}s)" -ForegroundColor Green
        } else {
            Write-Host "FAIL  $name (${seconds}s)" -ForegroundColor Red
            $failed++
        }
        foreach ($reason in $reasons) { Write-Host "      $reason" -ForegroundColor Yellow }
    }
}

if ($failed) {
    Write-Host "$failed of 4 cases failed." -ForegroundColor Red
    exit 1
}
Write-Host "All 4 cases passed." -ForegroundColor Green
exit 0
