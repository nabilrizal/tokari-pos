-- 0.11.0: what customers owed, and what suppliers were owed, before Tokari.
-- Runs with foreign keys off; see Db::apply_migrations.

-- Kind opening is such a debt; one that names another in undoes takes it back.
CREATE TABLE debt_move_new (
  id TEXT PRIMARY KEY,
  customer_id TEXT NOT NULL REFERENCES customer(id),
  at TEXT NOT NULL,
  business_date TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('sale','payment','return','opening')),
  amount INTEGER NOT NULL,
  sale_id TEXT REFERENCES sale(id),
  due_date TEXT,
  -- For a payment.
  method TEXT CHECK (method IN ('cash','qris','transfer','card')),
  reference TEXT NOT NULL DEFAULT '',
  shift_id TEXT REFERENCES shift(id),
  undoes TEXT UNIQUE REFERENCES debt_move(id)
) STRICT;
INSERT INTO debt_move_new (rowid, id, customer_id, at, business_date, user_id, kind, amount,
                           sale_id, due_date, method, reference, shift_id)
  SELECT rowid, id, customer_id, at, business_date, user_id, kind, amount, sale_id, due_date,
         method, reference, shift_id FROM debt_move;
DROP TABLE debt_move;
ALTER TABLE debt_move_new RENAME TO debt_move;
CREATE INDEX debt_move_customer ON debt_move (customer_id);
CREATE INDEX debt_move_shift ON debt_move (shift_id);
CREATE INDEX debt_move_date ON debt_move (business_date);
CREATE INDEX debt_move_opening ON debt_move (kind) WHERE kind = 'opening';

CREATE TABLE supplier_move_new (
  id TEXT PRIMARY KEY,
  supplier_id TEXT NOT NULL REFERENCES supplier(id),
  at TEXT NOT NULL, business_date TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('purchase','payment','change','opening')),
  amount INTEGER NOT NULL,
  purchase_id TEXT REFERENCES purchase(id),
  due_date TEXT,
  -- Cash is from the drawer when shift_id is set.
  method TEXT CHECK (method IN ('cash','transfer')),
  note TEXT NOT NULL DEFAULT '',
  shift_id TEXT REFERENCES shift(id),
  undoes TEXT UNIQUE REFERENCES supplier_move(id)
) STRICT;
INSERT INTO supplier_move_new (rowid, id, supplier_id, at, business_date, user_id, kind, amount,
                               purchase_id, due_date, method, note, shift_id)
  SELECT rowid, id, supplier_id, at, business_date, user_id, kind, amount, purchase_id,
         due_date, method, note, shift_id FROM supplier_move;
DROP TABLE supplier_move;
ALTER TABLE supplier_move_new RENAME TO supplier_move;
CREATE INDEX supplier_move_supplier ON supplier_move (supplier_id);
CREATE INDEX supplier_move_shift ON supplier_move (shift_id) WHERE shift_id IS NOT NULL;
CREATE INDEX supplier_move_date ON supplier_move (business_date);
CREATE INDEX supplier_move_opening ON supplier_move (kind) WHERE kind = 'opening';
