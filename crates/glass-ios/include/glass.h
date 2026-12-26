// The Glass viewer, for the Swift app. Implemented in ../src/c_api.rs; change both together.
#pragma once
#include <CoreVideo/CoreVideo.h>
#include <stdbool.h>
#include <stdint.h>

typedef struct GlassSession GlassSession;

/// Once, first: the app's private folder, the phone's name, its screen's fastest refresh rate.
void glass_start(const char *_Nonnull dir, const char *_Nonnull name, double hz);

/// Connects to an address or a link, and keeps reconnecting until closed. Blocks while a local
/// address is asked who it is. Null if that fails; `error` then holds why, to `glass_free`, and
/// `again` whether trying again could help.
GlassSession *_Nullable glass_open(const char *_Nonnull address, char *_Nullable *_Nullable error, bool *_Nullable again);

/// Ends the session. One thread at a time may use a session, and none after this.
void glass_close(GlassSession *_Nullable s);

/// Waits for a new picture or status, `ms` at most.
void glass_wait(GlassSession *_Nonnull s, uint32_t ms);

/// The newest picture, or null if it was already given.
CVPixelBufferRef _Nullable glass_picture(GlassSession *_Nonnull s) CF_RETURNS_RETAINED;

/// The size the picture is shown at, in pixels. No video comes before the first one.
void glass_viewport(GlassSession *_Nonnull s, uint32_t width, uint32_t height);

/// How it's going, as JSON, to `glass_free`: state (connecting, live, refused), msg, width,
/// height, codec, display (the one shown), displays (all of them), fps, ms (captured there to decoded here), rtt, decoded, dropped.
char *_Nonnull glass_status(GlassSession *_Nonnull s);

/// What the computer said since last asked, as a JSON array to `glass_free`, or null for
/// nothing: `welcome` (a new connection: start over), `chats`, `agentStatus`, `agentAction`,
/// `agentAsk`, `agentAnswered` and `error`, as `ServerMsg` in glass-host's control.rs.
char *_Nullable glass_messages(GlassSession *_Nonnull s);

/// Says something to the computer: `chats`, `agent`, `agentAnswer` or `selectDisplay`, as
/// `ClientMsg` in control.rs. False for anything else. Lost if the connection is down.
bool glass_send(GlassSession *_Nonnull s, const char *_Nonnull message);

void glass_free(char *_Nullable s);
