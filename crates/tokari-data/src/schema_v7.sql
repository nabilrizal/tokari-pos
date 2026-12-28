-- 0.9.0: purchases, supplier debts, stocktakes, expenses, and reports.
-- Runs with foreign keys off; see Db::apply_migrations.

-- Where a product belongs, and what happens when more is sold than there is.
ALTER TABLE product ADD COLUMN category TEXT NOT NULL DEFAULT '';
ALTER TABLE product ADD COLUMN brand TEXT NOT NULL DEFAULT '';
ALTER TABLE product ADD COLUMN shelf TEXT NOT NULL DEFAULT '';
ALTER TABLE product ADD COLUMN when_short TEXT NOT NULL DEFAULT 'warn'
  CHECK (when_short IN ('allow','warn','block'));

CREATE TABLE price_change (
  id TEXT PRIMARY KEY,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  old INTEGER NOT NULL, new INTEGER NOT NULL
) STRICT;
CREATE INDEX price_change_unit ON price_change (product_unit_id);

CREATE TABLE supplier (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  phone TEXT NOT NULL DEFAULT '',
  archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL
) STRICT;

-- As first saved. What was wrong is set right by purchase_change.
CREATE TABLE purchase (
  id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE,
  supplier_id TEXT NOT NULL REFERENCES supplier(id),
  -- The number on the supplier's paper.
  invoice TEXT NOT NULL DEFAULT '',
  business_date TEXT NOT NULL, created_at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  -- As typed, such as 10%+5%.
  discount TEXT NOT NULL DEFAULT '',
  freight INTEGER NOT NULL CHECK (freight >= 0),
  -- As typed, such as 11%, and what it came to.
  tax_text TEXT NOT NULL, tax INTEGER NOT NULL CHECK (tax >= 0),
  -- 1 if the tax is claimed back and so is not a cost.
  tax_credited INTEGER NOT NULL,
  total INTEGER NOT NULL CHECK (total >= 0),
  due_date TEXT NOT NULL
) STRICT;
CREATE INDEX purchase_date ON purchase (business_date);
CREATE INDEX purchase_supplier ON purchase (supplier_id);

CREATE TABLE purchase_item (
  id TEXT PRIMARY KEY,
  purchase_id TEXT NOT NULL REFERENCES purchase(id),
  line_no INTEGER NOT NULL,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  name TEXT NOT NULL, unit_name TEXT NOT NULL,
  factor_milli INTEGER NOT NULL,
  qty_milli INTEGER NOT NULL CHECK (qty_milli >= 0),
  bonus_milli INTEGER NOT NULL CHECK (bonus_milli >= 0),
  price INTEGER NOT NULL CHECK (price >= 0),
  discount TEXT NOT NULL DEFAULT '',
  -- What is paid for the line, and what it cost with freight and the like.
  net INTEGER NOT NULL, cost INTEGER NOT NULL
) STRICT;
CREATE INDEX purchase_item_purchase ON purchase_item (purchase_id);
CREATE INDEX purchase_item_unit ON purchase_item (product_unit_id);

-- kind price: one line was bought at new_price each.
-- kind void: all of it is taken back.
CREATE TABLE purchase_change (
  id TEXT PRIMARY KEY,
  purchase_id TEXT NOT NULL REFERENCES purchase(id),
  purchase_item_id TEXT REFERENCES purchase_item(id),
  kind TEXT NOT NULL CHECK (kind IN ('price','void')),
  business_date TEXT NOT NULL, at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  reason TEXT NOT NULL,
  new_price INTEGER,
  -- What is owed more, and what the goods cost more.
  amount INTEGER NOT NULL, cost INTEGER NOT NULL
) STRICT;
CREATE INDEX purchase_change_purchase ON purchase_change (purchase_id);
CREATE INDEX purchase_change_date ON purchase_change (business_date);

-- What the shop owes a supplier is the sum of amount. A payment subtracts; one
-- that adds is money the supplier gave back.
CREATE TABLE supplier_move (
  id TEXT PRIMARY KEY,
  supplier_id TEXT NOT NULL REFERENCES supplier(id),
  at TEXT NOT NULL, business_date TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('purchase','payment','change')),
  amount INTEGER NOT NULL,
  purchase_id TEXT REFERENCES purchase(id),
  due_date TEXT,
  -- Cash is from the drawer when shift_id is set.
  method TEXT CHECK (method IN ('cash','transfer')),
  note TEXT NOT NULL DEFAULT '',
  shift_id TEXT REFERENCES shift(id)
) STRICT;
CREATE INDEX supplier_move_supplier ON supplier_move (supplier_id);
CREATE INDEX supplier_move_shift ON supplier_move (shift_id) WHERE shift_id IS NOT NULL;
CREATE INDEX supplier_move_date ON supplier_move (business_date);

-- A negative amount undoes the expense in undoes.
CREATE TABLE expense (
  id TEXT PRIMARY KEY,
  at TEXT NOT NULL, business_date TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  category TEXT NOT NULL,
  amount INTEGER NOT NULL CHECK (amount <> 0),
  note TEXT NOT NULL DEFAULT '',
  -- Set if it was paid from the drawer.
  cash_move_id TEXT REFERENCES cash_move(id),
  undoes TEXT UNIQUE REFERENCES expense(id)
) STRICT;
CREATE INDEX expense_date ON expense (business_date);

-- One row per time the shelves are counted. is_open works as in shift.
CREATE TABLE stocktake (
  id TEXT PRIMARY KEY,
  is_open INTEGER UNIQUE CHECK (is_open = 1),
  -- Empty for the whole shop.
  shelf TEXT NOT NULL,
  opened_at TEXT NOT NULL, opened_by TEXT NOT NULL REFERENCES user(id),
  closed_at TEXT, closed_by TEXT REFERENCES user(id),
  cancelled INTEGER NOT NULL DEFAULT 0
) STRICT;

-- recorded is the stock on record at the moment it was counted, so that sales
-- before the stocktake ends do not matter.
CREATE TABLE stocktake_item (
  stocktake_id TEXT NOT NULL REFERENCES stocktake(id),
  product_id TEXT NOT NULL REFERENCES product(id),
  counted_milli INTEGER NOT NULL, recorded_milli INTEGER NOT NULL,
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  PRIMARY KEY (stocktake_id, product_id)
) STRICT;

-- average_e4 is the average cost after the move; NULL if unknown, and for moves
-- before 0.9.0 other than the last. adjust is what went straight to profit.
CREATE TABLE stock_move_new (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES product(id),
  at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  kind TEXT NOT NULL CHECK (kind IN ('sale','receive','count','void','return',
                                     'purchase','send_back','adjust','cost')),
  qty_milli INTEGER NOT NULL, balance_milli INTEGER NOT NULL,
  cost_e4 INTEGER, average_e4 INTEGER,
  adjust INTEGER NOT NULL DEFAULT 0,
  reason TEXT NOT NULL DEFAULT '',
  sale_id TEXT REFERENCES sale(id),
  purchase_id TEXT REFERENCES purchase(id)
) STRICT;
INSERT INTO stock_move_new (rowid, id, product_id, at, user_id, kind, qty_milli,
                            balance_milli, cost_e4, sale_id)
  SELECT rowid, id, product_id, at, user_id, kind, qty_milli, balance_milli, cost_e4, sale_id
  FROM stock_move;
DROP TABLE stock_move;
ALTER TABLE stock_move_new RENAME TO stock_move;
UPDATE stock_move SET average_e4 = p.avg_cost_e4
  FROM (SELECT x.id, x.avg_cost_e4,
               (SELECT max(m.rowid) FROM stock_move m WHERE m.product_id = x.id) AS latest
        FROM product x) p
  WHERE stock_move.rowid = p.latest;
CREATE INDEX stock_move_product ON stock_move (product_id, at);
CREATE INDEX stock_move_adjust ON stock_move (at) WHERE adjust <> 0;

-- Reports read days, months, and years at a time.
CREATE INDEX sale_date ON sale (business_date);
CREATE INDEX audit_drawer ON audit_log (at) WHERE action = 'drawer.opened';
