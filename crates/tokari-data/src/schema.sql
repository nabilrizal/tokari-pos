CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;

CREATE TABLE user (
  id TEXT PRIMARY KEY, name TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('admin','cashier')),
  pin_hash TEXT NOT NULL, recovery_hash TEXT,
  failed_count INTEGER NOT NULL DEFAULT 0, locked_until TEXT,
  active INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE product (
  id TEXT PRIMARY KEY, name TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL
) STRICT;

CREATE TABLE product_unit (
  id TEXT PRIMARY KEY,
  product_id TEXT NOT NULL REFERENCES product(id),
  name TEXT NOT NULL,
  factor_milli INTEGER NOT NULL CHECK (factor_milli > 0),
  is_base INTEGER NOT NULL DEFAULT 0,
  sell_price INTEGER NOT NULL CHECK (sell_price >= 0)
) STRICT;

CREATE TABLE product_barcode (
  barcode TEXT NOT NULL,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  PRIMARY KEY (barcode, product_unit_id)
) STRICT;

CREATE TABLE sale (
  id TEXT PRIMARY KEY, number TEXT NOT NULL UNIQUE,
  business_date TEXT NOT NULL, created_at TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES user(id),
  currency TEXT NOT NULL, total INTEGER NOT NULL
) STRICT;

CREATE TABLE sale_item (
  id TEXT PRIMARY KEY,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  line_no INTEGER NOT NULL,
  product_unit_id TEXT NOT NULL REFERENCES product_unit(id),
  name TEXT NOT NULL, unit_name TEXT NOT NULL,
  factor_milli INTEGER NOT NULL, qty_milli INTEGER NOT NULL CHECK (qty_milli > 0),
  unit_price INTEGER NOT NULL, subtotal INTEGER NOT NULL
) STRICT;

CREATE TABLE payment (
  id TEXT PRIMARY KEY,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  method TEXT NOT NULL CHECK (method IN ('cash')),
  amount INTEGER NOT NULL, tendered INTEGER NOT NULL, change INTEGER NOT NULL
) STRICT;

CREATE TABLE print_job (
  id TEXT PRIMARY KEY,
  sale_id TEXT NOT NULL REFERENCES sale(id),
  status TEXT NOT NULL CHECK (status IN ('pending','sent','failed')),
  attempts INTEGER NOT NULL DEFAULT 0, last_error TEXT, created_at TEXT NOT NULL
) STRICT;

CREATE TABLE audit_log (
  seq INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL,
  user_id TEXT, action TEXT NOT NULL, detail TEXT,
  prev_hash TEXT, hash TEXT NOT NULL
) STRICT;

-- Lookups by parent. Without these, finding one row reads the whole table.
CREATE INDEX product_unit_product ON product_unit (product_id);
CREATE INDEX product_barcode_unit ON product_barcode (product_unit_id);
CREATE INDEX sale_item_sale ON sale_item (sale_id);
CREATE INDEX payment_sale ON payment (sale_id);
CREATE INDEX print_job_sale ON print_job (sale_id);
