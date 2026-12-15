-- ============================================
-- EmuWorld — Système d'amis (friendships + presence)
-- Exécuter dans Supabase SQL Editor
-- ============================================

-- 1. Table friendships
CREATE TABLE IF NOT EXISTS friendships (
  id uuid DEFAULT gen_random_uuid() PRIMARY KEY,
  requester_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  addressee_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
  status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'blocked')),
  created_at timestamptz DEFAULT now(),
  updated_at timestamptz DEFAULT now(),
  UNIQUE (requester_id, addressee_id)
);

-- Index pour les requêtes fréquentes
CREATE INDEX idx_friendships_requester ON friendships(requester_id, status);
CREATE INDEX idx_friendships_addressee ON friendships(addressee_id, status);

-- 2. Table presence (statut en temps réel)
CREATE TABLE IF NOT EXISTS presence (
  user_id uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
  status text NOT NULL DEFAULT 'online' CHECK (status IN ('online', 'playing', 'offline')),
  current_game text,
  current_console text,
  updated_at timestamptz DEFAULT now()
);

-- 3. RLS (Row Level Security)
ALTER TABLE friendships ENABLE ROW LEVEL SECURITY;
ALTER TABLE presence ENABLE ROW LEVEL SECURITY;

-- Friendships: un user peut voir les friendships qui le concernent
CREATE POLICY "Users can view own friendships"
  ON friendships FOR SELECT
  USING (auth.uid() = requester_id OR auth.uid() = addressee_id);

-- Friendships: un user peut créer une demande (il est le requester)
CREATE POLICY "Users can send friend requests"
  ON friendships FOR INSERT
  WITH CHECK (auth.uid() = requester_id AND status = 'pending');

-- Friendships: un user peut modifier (accepter/bloquer) les demandes qui lui sont adressées
-- OU supprimer ses propres demandes
CREATE POLICY "Users can update friendships addressed to them"
  ON friendships FOR UPDATE
  USING (auth.uid() = addressee_id OR auth.uid() = requester_id);

-- Friendships: un user peut supprimer (unfriend) ses relations
CREATE POLICY "Users can delete own friendships"
  ON friendships FOR DELETE
  USING (auth.uid() = requester_id OR auth.uid() = addressee_id);

-- Presence: chacun peut lire la presence de tout le monde (pour les amis)
CREATE POLICY "Anyone can view presence"
  ON presence FOR SELECT
  USING (true);

-- Presence: chacun ne peut modifier que sa propre présence
CREATE POLICY "Users can update own presence"
  ON presence FOR INSERT
  WITH CHECK (auth.uid() = user_id);

CREATE POLICY "Users can upsert own presence"
  ON presence FOR UPDATE
  USING (auth.uid() = user_id);

-- 4. Fonction pour mettre à jour updated_at automatiquement
CREATE OR REPLACE FUNCTION update_updated_at()
RETURNS TRIGGER AS $$
BEGIN
  NEW.updated_at = now();
  RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER friendships_updated_at
  BEFORE UPDATE ON friendships
  FOR EACH ROW EXECUTE FUNCTION update_updated_at();

CREATE TRIGGER presence_updated_at
  BEFORE UPDATE ON presence
  FOR EACH ROW EXECUTE FUNCTION update_updated_at();

-- 5. Realtime — activer pour recevoir les notifications en temps réel
ALTER PUBLICATION supabase_realtime ADD TABLE friendships;
ALTER PUBLICATION supabase_realtime ADD TABLE presence;
