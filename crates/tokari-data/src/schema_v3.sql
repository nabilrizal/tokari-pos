-- 0.5.0: corrections to a sale, and the cash drawer.

-- One row per time the drawer is opened. is_open is 1 or NULL, so that UNIQUE
-- allows any number of closed rows and a single open one.
CREATE TABLE shift (
  id TEXT PRIMARY KEY,
  is_open INTEGER UNIQUE CHECK (is_open = 1),
  opened_at TEXT NOT NULL, opened_by TEXT NOT NULL REFERENCES user(id),
  opening INTEGER NOT NULL CHECK (opening >= 0),
  closed_at TEXT, closed_by TEXT REFERENCES user(id),
  -- Fixed when closed. count_detail is like 100000x3,500x2.
  expected INTEGER, counted INTEGER, count_detail TEXT, note TEXT
) STRICT;

CREATE TABLE cash_move (
  id TEXT PRIMARY KEY,
  shift_id TEXT NOT NULL REFERENCES shift(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('in','out')),
  amount INTEGER NOT NULL CHECK (amount > 0),
  reason TEXT NOT NULL
) STRICT;
CREATE INDEX cash_move_shift ON cash_move (shift_id);

ALTER TABLE sale ADD COLUMN shift_id TEXT REFERENCES shift(id);
CREATE INDEX sale_shift ON sale (shift_id);

CREATE TABLE sale_return (
  id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  kind TEXT NOT NULL CHECK (kind IN ('void','return')),
  business_date TEXT NOT NULL, created_at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  reason TEXT NOT NULL,
  total INTEGER NOT NULL,
  shift_id TEXT REFERENCES shift(id)
) STRICT;
CREATE INDEX sale_return_sale ON sale_return (sale_id);
CREATE INDEX sale_return_date ON sale_return (business_date);
CREATE INDEX sale_return_shift ON sale_return (shift_id);

CREATE TABLE sale_return_item (
  id TEXT PRIMARY KEY,
  return_id TEXT NOT NULL REFERENCES sale_return(id),
  sale_item_id TEXT NOT NULL REFERENCES sale_item(id),
  qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
  amount INTEGER NOT NULL,
  -- This share of the line's cost; NULL if that was not known.
  cost INTEGER,
  restocked INTEGER NOT NULL
) STRICT;
CREATE INDEX sale_return_item_return ON sale_return_item (return_id);
CREATE INDEX sale_return_item_item ON sale_return_item (sale_item_id);

-- A CHECK cannot be changed in place, so the table is built again with the two
-- new kinds. The rowid is the order things happened in.
CREATE TABLE stock_move_new (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES product(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('sale','receive','count','void','return')),
  qty_milli INTEGER NOT NULL, balance_milli INTEGER NOT NULL,
  cost_e4 INTEGER,
  sale_id TEXT REFERENCES sale(id)
) STRICT;
INSERT INTO stock_move_new (rowid, id, product_id, at, user_id, kind, qty_milli,
                            balance_milli, cost_e4, sale_id)
  SELECT rowid, id, product_id, at, user_id, kind, qty_milli, balance_milli, cost_e4, sale_id
  FROM stock_move;
DROP TABLE stock_move;
ALTER TABLE stock_move_new RENAME TO stock_move;
CREATE INDEX stock_move_product ON stock_move (product_id);
