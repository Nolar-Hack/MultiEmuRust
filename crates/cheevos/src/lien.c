/* Entre rcheevos et Rust : rien que des nombres et des textes, pour ne pas recopier ses structures. */
#include "rc_client.h"
#include "rc_hash.h"
#include <string.h>

typedef uint32_t (*mer_read)(void* me, uint32_t address, uint8_t* out, uint32_t n);
typedef void (*mer_call)(void* me, const char* url, const char* post, void* then, void* data);
typedef void (*mer_done)(void* me, int what, int result, const char* error);
typedef void (*mer_event)(void* me, uint32_t type, uint32_t id, uint32_t points, const char* title, const char* text);
typedef struct { mer_read read; mer_call call; mer_done done; mer_event event; } mer_hooks;

typedef struct {
  uint32_t id, points, kind, bucket, unlocked;
  float percent, rarity;
  int64_t time;
  const char *title, *text, *progress, *badge, *locked;
} mer_award;

static mer_hooks hooks;

static uint32_t RC_CCONV on_read(uint32_t a, uint8_t* out, uint32_t n, rc_client_t* c) { return hooks.read(rc_client_get_userdata(c), a, out, n); }
static void RC_CCONV on_call(const rc_api_request_t* r, rc_client_server_callback_t then, void* data, rc_client_t* c) {
  hooks.call(rc_client_get_userdata(c), r->url, r->post_data, (void*)then, data);
}
static void RC_CCONV on_event(const rc_client_event_t* e, rc_client_t* c) {
  const rc_client_achievement_t* a = e->achievement;
  if (a) hooks.event(rc_client_get_userdata(c), e->type, a->id, a->points, a->title, a->description);
  else hooks.event(rc_client_get_userdata(c), e->type, 0, 0, "", e->server_error ? e->server_error->error_message : "");
}
static void RC_CCONV on_done(int result, const char* error, rc_client_t* c, void* what) { hooks.done(rc_client_get_userdata(c), (int)(size_t)what, result, error); }

rc_client_t* mer_new(const mer_hooks* h, void* me) {
  rc_client_t* c;
  hooks = *h;
  c = rc_client_create(on_read, on_call);
  if (!c) return c;
  rc_client_set_userdata(c, me);
  rc_client_set_event_handler(c, on_event);
  /* Rembobiner et charger une partie sont permis ici : ce n'est donc jamais le mode « hardcore ». */
  rc_client_set_hardcore_enabled(c, 0);
  return c;
}
void mer_password(rc_client_t* c, const char* user, const char* pass) { rc_client_begin_login_with_password(c, user, pass, on_done, (void*)1); }
void mer_token(rc_client_t* c, const char* user, const char* token) { rc_client_begin_login_with_token(c, user, token, on_done, (void*)1); }
void mer_load(rc_client_t* c, const char* hash) { rc_client_begin_load_game(c, hash, on_done, (void*)2); }
void mer_media(rc_client_t* c, const char* hash) { rc_client_begin_change_media(c, hash, on_done, (void*)3); }
void mer_answer(void* then, void* data, int status, const char* body, size_t n) {
  rc_api_server_response_t r;
  memset(&r, 0, sizeof(r));
  r.body = body; r.body_length = n; r.http_status_code = status;
  ((rc_client_server_callback_t)then)(&r, data);
}
int mer_user(const rc_client_t* c, const char** name, const char** login, const char** token, uint32_t* score) {
  const rc_client_user_t* u = rc_client_get_user_info(c);
  if (!u) return 0;
  *name = u->display_name; *login = u->username; *token = u->token; *score = u->score_softcore + u->score;
  return 1;
}
int mer_game(const rc_client_t* c, const char** title, const char** badge) {
  const rc_client_game_t* g = rc_client_is_game_loaded(c) ? rc_client_get_game_info(c) : 0;
  if (!g || !g->id) return 0;
  *title = g->title; *badge = g->badge_url;
  return 1;
}
void mer_awards(rc_client_t* c, void (*each)(void*, const mer_award*), void* to) {
  uint32_t i, j;
  rc_client_achievement_list_t* l = rc_client_create_achievement_list(c, RC_CLIENT_ACHIEVEMENT_CATEGORY_CORE, RC_CLIENT_ACHIEVEMENT_LIST_GROUPING_PROGRESS);
  if (!l) return;
  for (i = 0; i < l->num_buckets; i++) for (j = 0; j < l->buckets[i].num_achievements; j++) {
    const rc_client_achievement_t* a = l->buckets[i].achievements[j];
    mer_award m;
    memset(&m, 0, sizeof(m));
    m.id = a->id; m.points = a->points; m.kind = a->type; m.bucket = l->buckets[i].bucket_type; m.unlocked = a->unlocked;
    m.percent = a->measured_percent; m.rarity = a->rarity; m.time = (int64_t)a->unlock_time;
    m.title = a->title; m.text = a->description; m.progress = a->measured_progress; m.badge = a->badge_url; m.locked = a->badge_locked_url;
    each(to, &m);
  }
  rc_client_destroy_achievement_list(l);
}

/* --- Empreinte du jeu --- */
typedef size_t (*mer_sector)(void* me, uint32_t sector, uint8_t* out, size_t n);
static mer_sector disc_read;
static void* disc_me;
static void* RC_CCONV cd_open(const char* path, uint32_t track) { (void)path; return track == 1 || track == RC_HASH_CDTRACK_FIRST_DATA ? &disc_me : 0; }
static size_t RC_CCONV cd_read(void* h, uint32_t sector, void* out, size_t n) { (void)h; return disc_read(disc_me, sector, (uint8_t*)out, n); }
static void RC_CCONV cd_close(void* h) { (void)h; }
static uint32_t RC_CCONV cd_first(void* h) { (void)h; return 0; }

int mer_hash_rom(char out[33], uint32_t console, const uint8_t* rom, size_t n) {
  rc_hash_iterator_t i;
  int ok;
  rc_hash_initialize_iterator(&i, "jeu", rom, n);
  ok = rc_hash_generate(out, console, &i);
  rc_hash_destroy_iterator(&i);
  return ok;
}
/* Un seul appel à la fois : le verrou est côté Rust. */
int mer_hash_disc(char out[33], uint32_t console, mer_sector read, void* me) {
  rc_hash_iterator_t i;
  int ok;
  disc_read = read; disc_me = me;
  rc_hash_initialize_iterator(&i, "jeu.cue", 0, 0);
  i.callbacks.cdreader.open_track = cd_open;
  i.callbacks.cdreader.read_sector = cd_read;
  i.callbacks.cdreader.close_track = cd_close;
  i.callbacks.cdreader.first_track_sector = cd_first;
  i.callbacks.cdreader.open_track_iterator = 0;
  ok = rc_hash_generate(out, console, &i);
  rc_hash_destroy_iterator(&i);
  return ok;
}
