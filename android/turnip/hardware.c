/* Remplace, pour Turnip, une bibliothèque du système qu'Android interdit aux applications.
   Le pilote ne s'en sert que pour partager des images avec l'écran, ce qu'on ne lui demande pas. */
#include <errno.h>
int hw_get_module(const char *id, const void **module) { (void)id; (void)module; return -ENOENT; }
