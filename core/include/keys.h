#ifndef KEYS_H
#define KEYS_H
typedef struct KeysHandle KeysHandle;
typedef void (*KeysEventCallback)(void *ctx, const char *json);
KeysHandle *keys_open(const char *dir);
/* 返回值必须用 keys_free 释放 */
char *keys_call(const KeysHandle *h, const char *json);
void keys_free(char *s);
void keys_on_event(const KeysHandle *h, KeysEventCallback cb, void *ctx);
void keys_close(KeysHandle *h);
#endif
