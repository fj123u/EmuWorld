-- playtime_games.seconds était plafonné à 876 000 s (243 h) par
-- playtime_seconds_max, alors que seconds_sane autorise déjà 3 600 000 s
-- (1 000 h). L'app envoie tous les jeux en un seul upsert : un seul jeu
-- au-delà de 243 h faisait refuser la synchro de tous les autres.
-- seconds_sane reste le garde-fou.
alter table public.playtime_games drop constraint if exists playtime_seconds_max;
