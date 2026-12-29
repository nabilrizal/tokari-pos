-- 0.10.0: many products changed at once, and back again.
-- Runs with foreign keys off; see Db::apply_migrations.

CREATE TABLE bulk_change (
  id TEXT PRIMARY KEY,
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  -- What was done, as shown.
  title TEXT NOT NULL,
  field TEXT NOT NULL CHECK (field IN ('price','category','brand','shelf')),
  undone_at TEXT,
  undone_by TEXT REFERENCES user(id)
) STRICT;

CREATE TABLE bulk_item (
  bulk_change_id TEXT NOT NULL REFERENCES bulk_change(id),
  -- A product_unit when the field is price, or else a product.
  target_id TEXT NOT NULL,
  old TEXT NOT NULL,
  new TEXT NOT NULL,
  PRIMARY KEY (bulk_change_id, target_id)
) STRICT, WITHOUT ROWID;

-- For labels of what changed lately.
CREATE INDEX price_change_at ON price_change (at);
