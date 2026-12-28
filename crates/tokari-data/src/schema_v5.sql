-- 0.7.0: roles, notes that survive a power cut, and goods back without a note.
-- Runs with foreign keys off; see Db::apply_migrations.

CREATE TABLE user_new (
  id TEXT PRIMARY KEY, name TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('owner','admin','supervisor','stock','cashier')),
  pin_hash TEXT NOT NULL, recovery_hash TEXT,
  failed_count INTEGER NOT NULL DEFAULT 0, locked_until TEXT,
  active INTEGER NOT NULL DEFAULT 1
) STRICT;
INSERT INTO user_new (rowid, id, name, role, pin_hash, recovery_hash, failed_count,
                      locked_until, active)
  SELECT rowid, id, name, CASE role WHEN 'admin' THEN 'owner' ELSE role END, pin_hash,
         recovery_hash, failed_count, locked_until, active FROM user;
DROP TABLE user;
ALTER TABLE user_new RENAME TO user;

-- Other names, separated by commas, and the place among the quick keys.
ALTER TABLE product ADD COLUMN alias TEXT NOT NULL DEFAULT '';
ALTER TABLE product ADD COLUMN quick_pos INTEGER;
CREATE INDEX product_quick ON product (quick_pos) WHERE quick_pos IS NOT NULL;

-- Notes not paid yet: the one on screen, and those set aside.
CREATE TABLE draft (
  id TEXT PRIMARY KEY,
  held INTEGER NOT NULL,
  label TEXT NOT NULL DEFAULT '',
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id)
) STRICT;
CREATE UNIQUE INDEX draft_open ON draft (held) WHERE held = 0;

CREATE TABLE draft_line (
  draft_id TEXT NOT NULL REFERENCES draft(id) ON DELETE CASCADE,
  line_no INTEGER NOT NULL,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  name TEXT NOT NULL, unit_name TEXT NOT NULL,
  factor_milli INTEGER NOT NULL, qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
  unit_price INTEGER NOT NULL,
  PRIMARY KEY (draft_id, line_no)
) STRICT;

-- sale_id is NULL for goods brought back without their note.
CREATE TABLE sale_return_new (
  id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE,
  sale_id TEXT REFERENCES sale(id),
  kind TEXT NOT NULL CHECK (kind IN ('void','return')),
  business_date TEXT NOT NULL, created_at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  -- Who allowed it, if that was someone else.
  approved_by TEXT REFERENCES user(id),
  reason TEXT NOT NULL,
  total INTEGER NOT NULL,
  shift_id TEXT REFERENCES shift(id)
) STRICT;
INSERT INTO sale_return_new (rowid, id, number, sale_id, kind, business_date, created_at,
                             user_id, reason, total, shift_id)
  SELECT rowid, id, number, sale_id, kind, business_date, created_at, user_id, reason, total,
         shift_id FROM sale_return;

-- What came back is written out, as there may be no sale line to read it from.
CREATE TABLE sale_return_item_new (
  id TEXT PRIMARY KEY,
  return_id TEXT NOT NULL REFERENCES sale_return(id),
  sale_item_id TEXT REFERENCES sale_item(id),
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  name TEXT NOT NULL, unit_name TEXT NOT NULL,
  factor_milli INTEGER NOT NULL,
  unit_price INTEGER NOT NULL,
  qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
  amount INTEGER NOT NULL,
  cost INTEGER,
  restocked INTEGER NOT NULL
) STRICT;
INSERT INTO sale_return_item_new (rowid, id, return_id, sale_item_id, product_unit_id, name,
                                  unit_name, factor_milli, unit_price, qty_milli, amount, cost,
                                  restocked)
  SELECT r.rowid, r.id, r.return_id, r.sale_item_id, i.product_unit_id, i.name, i.unit_name,
         i.factor_milli, i.unit_price, r.qty_milli, r.amount, r.cost, r.restocked
  FROM sale_return_item r JOIN sale_item i ON i.id = r.sale_item_id;

DROP TABLE sale_return_item;
DROP TABLE sale_return;
ALTER TABLE sale_return_new RENAME TO sale_return;
ALTER TABLE sale_return_item_new RENAME TO sale_return_item;
CREATE INDEX sale_return_sale ON sale_return (sale_id);
CREATE INDEX sale_return_date ON sale_return (business_date);
CREATE INDEX sale_return_shift ON sale_return (shift_id);
CREATE INDEX sale_return_item_return ON sale_return_item (return_id);
CREATE INDEX sale_return_item_item ON sale_return_item (sale_item_id);
