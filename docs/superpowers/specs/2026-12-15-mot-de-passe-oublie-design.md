# « Mot de passe oublié ? » — design court

**Pourquoi :** un joueur qui a oublié son mot de passe EmuWorld (compte e-mail, pas Google/Discord) n'a aujourd'hui aucun moyen de s'en sortir seul ; seul le développeur peut intervenir depuis le tableau de bord Supabase.

## Ce que le joueur voit

1. **Fenêtre de connexion** (mode connexion, pas inscription) : un lien « Mot de passe oublié ? » sous le champ mot de passe.
2. Il ouvre une vue « Réinitialiser le mot de passe » dans la même fenêtre : un champ e-mail prérempli avec ce qui était tapé, un bouton « Envoyer le lien », un lien « Retour à la connexion ».
3. Après l'envoi : « Si un compte existe pour cette adresse, un e-mail vient d'être envoyé. Ouvre le lien sur ce PC, EmuWorld s'ouvrira pour choisir un nouveau mot de passe. » Même message que le compte existe ou non.
4. **Lien de l'e-mail** → `auth-callback.html` (GitHub Pages) → `emuworld://auth-callback?code=…` → l'app échange le code. Si le client Supabase dit que c'est une récupération (`redirectType === "PASSWORD_RECOVERY"`), l'app ouvre la fenêtre **« Choisis un nouveau mot de passe »** : deux champs (nouveau, confirmation), bouton « Enregistrer ». Le joueur est déjà connecté ; après l'enregistrement, toast de réussite et fermeture.

## Règles

- Mot de passe : 6 caractères minimum (minimum Supabase), les deux champs identiques ; vérifié avant tout appel.
- E-mail vide ou sans « @ » : message, aucun appel.
- Erreurs Supabase traduites : serveur injoignable (existant), « réessaie dans N s » (existant), trop d'e-mails envoyés (`email rate limit exceeded`), adresse refusée par le serveur d'envoi (`Email address not authorized`, cas du SMTP Supabase par défaut), lien expiré ou invalide (`invalid flow state`, `code verifier`, `expired`), mot de passe identique à l'ancien (`should be different`), mot de passe trop court côté serveur.
- Le lien ne marche que sur le PC où la demande a été faite (PKCE : le vérificateur est dans l'app). Ouvert ailleurs, rien ne s'ouvre : le message d'envoi le dit.
- `redirectTo` = `authCallbackUrl()`, déjà autorisée dans Supabase (inscription) : aucune configuration nouvelle côté redirections.
- Logs (`log_event`) : demande envoyée / échec, récupération reçue, mot de passe changé / échec. Jamais l'e-mail ni le mot de passe.
- i18n FR/EN, `gamepad-nav-item` sur chaque nouvel élément interactif.

## Approches

- **Retour dans l'app par le lien existant (retenue)** : réutilise `auth-callback.html` et l'échange de code déjà en place ; rien à configurer de plus.
- Page web de saisie du mot de passe sur GitHub Pages : marcherait depuis un téléphone, mais demande une seconde implémentation (client Supabase dans la page, PKCE côté page) et une nouvelle adresse autorisée. Écartée pour l'instant.

## Hors sujet

Le panneau web (connexion de `index.html`), le changement de mot de passe quand on est déjà connecté, la configuration SMTP (réglage du développeur dans Supabase → Authentication → SMTP : sans elle, seules les adresses de l'équipe Supabase reçoivent l'e-mail).
