// The Sinclair core, for C: see ffi/src/lib.rs. A session is used from one thread at a time.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define ZX_INPUT 13
#define ZX_THUMB_WIDTH 96
#define ZX_THUMB_HEIGHT 72

typedef struct zx_session zx_session;

zx_session *zx_new(const char *roms, const char *model, char **error);
void zx_free(zx_session *s);
void zx_string_free(char *s);
void zx_bytes_free(uint8_t *p, size_t length);

// 0 it ran, 1 a frame ended, 2 the debugger stopped it.
int32_t zx_run(zx_session *s, uint64_t cycles);
void zx_run_together(zx_session *const *s, size_t count, double seconds, int32_t *stops);
uint64_t zx_now(const zx_session *s);
uint64_t zx_hz(const zx_session *s);
uint64_t zx_frame_cycles(const zx_session *s);

const uint32_t *zx_frame(const zx_session *s, uint64_t *number, size_t *width, size_t *height, float *aspect);
size_t zx_audio(zx_session *s, int16_t *out, size_t max);
void zx_levels(zx_session *s, float *out);
void zx_input(zx_session *s, const uint8_t *rows);
uint32_t zx_lights(zx_session *s);
bool zx_is_loading(const zx_session *s);
uint64_t zx_drive_writes(const zx_session *s, uint32_t drive);
uint8_t *zx_drive_image(const zx_session *s, uint32_t drive, size_t *length);
uint64_t zx_printed(zx_session *s);

// Commands take and give JSON: {"ok": …} or {"error": "…"}. With no session, the few that don't need one.
char *zx_command(zx_session *s, const char *name, const char *arguments);
void zx_peek(const zx_session *s, uint32_t address, uint8_t *out, size_t length);
bool zx_poke(zx_session *s, uint32_t address, const uint8_t *data, size_t length);
uint8_t *zx_save_state(zx_session *s, size_t *length);
char *zx_load_state(zx_session *s, const uint8_t *data, size_t length);
uint64_t zx_thumbnail(const zx_session *s, size_t index, uint32_t *out);
char *zx_screen_text(const zx_session *s);
