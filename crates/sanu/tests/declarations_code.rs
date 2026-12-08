//! The functions and scopes of the languages with a Tree-sitter grammar, and a
//! helper put in just above a method that stays. The method must stay paired with
//! itself, so that its opening reads as context and not as moved code. These are
//! the optional languages, so the tests need them all.

#![cfg(feature = "all-languages")]

use sanu::declarations::{Kind, keep_paired};
use sanu::diff::{Diff, Options, Pair};
use sanu::language::Language::{self, C, CSharp, Cpp, Go, Java, Kotlin, Php, Ruby, Swift};
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{GaveUp, Limits, MatchedBy, match_sources};
use sanu::moves;
use sanu::rows::Cell;

type Row = (Kind, String, Option<String>, Option<usize>);

/// Each declaration as its kind, name, key and parent.
fn summary(language: Language, text: &str) -> Vec<Row> {
    let plugin = language.plugin().unwrap();
    let found = plugin.declarations(&plugin.read(text));
    let rows = found.iter();
    rows.map(|it| (it.kind, it.name.clone(), it.key.clone(), it.parent))
        .collect()
}

fn row(kind: Kind, name: &str, parent: Option<usize>) -> Row {
    (kind, name.to_string(), None, parent)
}

fn keyed(kind: Kind, name: &str, key: &str, parent: Option<usize>) -> Row {
    (kind, name.to_string(), Some(key.to_string()), parent)
}

#[test]
fn go_methods_are_keyed_by_their_receiver() {
    let text = "package shop\n\ntype Shop struct {\n\tconfig int\n}\n\nfunc (s *Shop) Setup(config int) {\n\ts.config = config\n}\n\nfunc (s Pair[K]) Get() int {\n\treturn 1\n}\n\nfunc Total(order int) int {\n\treturn order\n}\n";
    assert_eq!(
        summary(Go, text),
        [
            keyed(Kind::Method, "Setup", "Shop", None),
            keyed(Kind::Method, "Get", "Pair", None),
            row(Kind::Function, "Total", None),
        ]
    );
}

#[test]
fn php_classes_hold_methods() {
    let text = "<?php\nnamespace App {\n    class Shop {\n        public function setup($c) { return 1; }\n        abstract function later();\n        public function checkout($o) { return $o; }\n    }\n    interface Priced { function price(); }\n    trait Logs { function log() { return 1; } }\n}\nfunction total($o) { return $o; }\n";
    assert_eq!(
        summary(Php, text),
        [
            row(Kind::Module, "App", None),
            row(Kind::Class, "Shop", Some(0)),
            row(Kind::Method, "setup", Some(1)),
            row(Kind::Method, "checkout", Some(1)),
            row(Kind::Trait, "Priced", Some(0)),
            row(Kind::Trait, "Logs", Some(0)),
            row(Kind::Method, "log", Some(5)),
            row(Kind::Function, "total", None),
        ]
    );
}

#[test]
fn ruby_classes_hold_methods_and_singleton_methods() {
    let text = "class Shop < Base\n  def setup(c)\n    @c = c\n  end\n\n  def checkout(o)\n    o\n  end\n\n  def self.make\n    new\n  end\n\n  class << self\n    def build\n      new\n    end\n  end\nend\n\nmodule A::B\n  def helper\n    1\n  end\nend\n\ndef total(o) = o\n";
    assert_eq!(
        summary(Ruby, text),
        [
            row(Kind::Class, "Shop", None),
            row(Kind::Method, "setup", Some(0)),
            row(Kind::Method, "checkout", Some(0)),
            keyed(Kind::Method, "make", "self", Some(0)),
            keyed(Kind::Class, "self", "<<", Some(0)),
            row(Kind::Method, "build", Some(4)),
            row(Kind::Module, "A::B", None),
            row(Kind::Function, "helper", Some(6)),
            row(Kind::Function, "total", None),
        ]
    );
}

#[test]
fn c_functions_are_named_by_their_declarator() {
    let text = "struct shop { int config; };\n\nvoid shop_setup(struct shop *shop, int config)\n{\n    shop->config = config;\n}\n\nstatic char *shop_name(struct shop *shop)\n{\n    return 0;\n}\n\nint shop_total(int order);\n\nint shop_total(int order)\n{\n    return order;\n}\n";
    assert_eq!(
        summary(C, text),
        [
            row(Kind::Function, "shop_setup", None),
            row(Kind::Function, "shop_name", None),
            row(Kind::Function, "shop_total", None),
        ]
    );
}

#[test]
fn cpp_classes_hold_methods_and_qualified_names_are_keyed() {
    let text = "namespace shop {\nclass Shop {\npublic:\n    void setup(int c) { config_ = c; }\n    int get() const;\n    ~Shop() { }\n    int checkout(int o) { return o; }\n};\n}\n\nint shop::Shop::get() const { return 1; }\n\nstatic int *total(int o) { return 0; }\n";
    assert_eq!(
        summary(Cpp, text),
        [
            row(Kind::Module, "shop", None),
            row(Kind::Class, "Shop", Some(0)),
            row(Kind::Method, "setup", Some(1)),
            row(Kind::Method, "~Shop", Some(1)),
            row(Kind::Method, "checkout", Some(1)),
            keyed(Kind::Method, "get", "shop::Shop", None),
            row(Kind::Function, "total", None),
        ]
    );
}

#[test]
fn java_classes_hold_methods_and_constructors() {
    let text = "class Shop {\n    Shop() { }\n\n    void setup(int c) { x = c; }\n\n    int checkout(int o) { return o; }\n\n    interface Priced {\n        int price();\n        default int total() { return 1; }\n    }\n}\n";
    assert_eq!(
        summary(Java, text),
        [
            row(Kind::Class, "Shop", None),
            row(Kind::Method, "Shop", Some(0)),
            row(Kind::Method, "setup", Some(0)),
            row(Kind::Method, "checkout", Some(0)),
            row(Kind::Trait, "Priced", Some(0)),
            row(Kind::Method, "total", Some(4)),
        ]
    );
}

#[test]
fn csharp_classes_hold_methods_properties_and_operators() {
    let text = "namespace App\n{\n    class Shop\n    {\n        void Setup(int c) { x = c; }\n        int Checkout(int o) { return o; }\n        int Count => 1;\n        public static Shop operator +(Shop a, Shop b) { return a; }\n        void Run() { int Local() { return 1; } }\n    }\n}\n";
    assert_eq!(
        summary(CSharp, text),
        [
            row(Kind::Module, "App", None),
            row(Kind::Class, "Shop", Some(0)),
            row(Kind::Method, "Setup", Some(1)),
            row(Kind::Method, "Checkout", Some(1)),
            row(Kind::Method, "Count", Some(1)),
            row(Kind::Method, "operator +", Some(1)),
            row(Kind::Method, "Run", Some(1)),
            row(Kind::Function, "Local", Some(6)),
        ]
    );
}

#[test]
fn swift_types_and_extensions_hold_methods() {
    let text = "struct Shop {\n    init(c: Int) {\n        x = c\n    }\n\n    func setup(c: Int) {\n        x = c\n    }\n\n    func checkout(o: Int) -> Int {\n        return o\n    }\n}\n\nextension Shop: Priced {\n    func price() -> Int {\n        return 1\n    }\n}\n\nprotocol Priced {\n    func price() -> Int\n}\n\nfunc total(o: Int) -> Int {\n    return o\n}\n";
    assert_eq!(
        summary(Swift, text),
        [
            row(Kind::Class, "Shop", None),
            row(Kind::Method, "init", Some(0)),
            row(Kind::Method, "setup", Some(0)),
            row(Kind::Method, "checkout", Some(0)),
            row(Kind::Impl, "Shop", None),
            row(Kind::Method, "price", Some(4)),
            row(Kind::Trait, "Priced", None),
            row(Kind::Function, "total", None),
        ]
    );
}

#[test]
fn kotlin_classes_and_objects_hold_methods() {
    let text = "class Shop(val a: Int) {\n    fun setup(c: Int) {\n        x = c\n    }\n\n    fun checkout(o: Int): Int {\n        return o\n    }\n\n    companion object {\n        fun make() = Shop(1)\n    }\n}\n\ninterface Priced {\n    fun price(): Int\n    fun total(): Int {\n        return 1\n    }\n}\n\nfun Shop.total(o: Int): Int {\n    return o\n}\n";
    assert_eq!(
        summary(Kotlin, text),
        [
            row(Kind::Class, "Shop", None),
            row(Kind::Method, "setup", Some(0)),
            row(Kind::Method, "checkout", Some(0)),
            row(Kind::Object, "Companion", Some(0)),
            row(Kind::Method, "make", Some(3)),
            row(Kind::Trait, "Priced", None),
            row(Kind::Method, "total", Some(5)),
            keyed(Kind::Function, "total", "Shop", None),
        ]
    );
}

#[test]
fn ranges_cover_header_and_body() {
    let cases = [
        (
            Go,
            "func f(a int) int {\n\treturn a\n}\n",
            "func f ( a int ) int {",
            "return a",
        ),
        (Ruby, "def f(a)\n  a + 1\nend\n", "def f ( a )", "a + 1"),
        (
            Kotlin,
            "fun f(a: Int) = a + 1\n",
            "fun f ( a : Int )",
            "= a + 1",
        ),
        (
            Cpp,
            "int A::f(int a) { return a; }\n",
            "int A :: f ( int a ) {",
            "return a ;",
        ),
    ];
    for (language, text, header, body) in cases {
        let plugin = language.plugin().unwrap();
        let source = plugin.read(text);
        let found = plugin.declarations(&source);
        let words = |range: std::ops::Range<usize>| {
            let each = range.map(|token| source.token_text(token));
            each.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(words(found[0].header.clone()), header, "{language:?}");
        assert_eq!(words(found[0].body.clone()), body, "{language:?}");
        assert_eq!(found[0].whole, 0..source.tokens.len(), "{language:?}");
    }
}

#[test]
fn a_syntax_error_gives_an_empty_list() {
    let cases = [
        (Go, "func f( {\n}\nfunc g() {\n}\n"),
        (Php, "<?php\nfunction f( { }\nfunction g() { }\n"),
        (Ruby, "def f(\nend\ndef g\n  1\nend\n"),
        (C, "int f( { }\nint g(void) { return 1; }\n"),
        (Cpp, "int f( { }\nint g() { return 1; }\n"),
        (Java, "class A { void f( { } void g() { } }\n"),
        (CSharp, "class A { void F( { } void G() { } }\n"),
        (Swift, "func f( {\n}\nfunc g() {\n}\n"),
        (Kotlin, "fun f( {\n}\nfun g() {\n}\n"),
    ];
    for (language, text) in cases {
        assert!(summary(language, text).is_empty(), "{language:?}");
    }
}

/// A method before and after a helper is taken out of it, in pieces: what comes
/// before it, its first lines, the code the helper takes, the call that replaces
/// that code, and the rest of the file. Then the helper's first line and its end.
struct Case {
    language: Language,
    before: &'static str,
    head: &'static str,
    block: &'static str,
    call: &'static str,
    after: &'static str,
    helper: &'static str,
    helper_end: &'static str,
}

impl Case {
    fn texts(&self) -> [String; 2] {
        let Case {
            before,
            head,
            block,
            call,
            after,
            helper,
            helper_end,
            ..
        } = self;
        [
            format!("{before}{head}{block}{after}"),
            format!("{before}{helper}{block}{helper_end}\n{head}{call}{after}"),
        ]
    }
}

const CASES: [Case; 9] = [
    Case {
        language: Go,
        before: "package shop

type Shop struct {
	config Config
}

func (s *Shop) Setup(config Config) {
	s.config = config
}

",
        head: "func (s *Shop) Checkout(order *Order, request *Request) error {
	account := order.Shop.Account
	location := account.LocationID
	if location == \"\" {
		return errors.New(\"no location\")
	}
	token := getToken(request)

",
        block: "	contact := Contact{}
	details := Details{
		Amount:   order.Total,
		Currency: order.Currency,
		Contact:  &contact,
	}
	if order.FirstName != \"\" {
		contact.Given = order.FirstName
		contact.Family = order.LastName
	}
	if order.Email != \"\" {
		contact.Email = order.Email
	}
	if order.Phone != \"\" {
		contact.Phone = order.Phone
	}
	if order.City != \"\" {
		contact.City = order.City
	}
",
        call: "	details := s.buildDetails(order)
",
        after: "
	return respond(location, token, details)
}
",
        helper: "func (s *Shop) buildDetails(order *Order) Details {
",
        helper_end: "	return details
}
",
    },
    Case {
        language: Php,
        before: "<?php

class Shop
{
    public function setup($config)
    {
        $this->config = $config;
    }

",
        head: "    public function checkout($order, $request)
    {
        $account = $order->shop->account;
        $location = $account->locationId;
        if (!$location) {
            throw new Exception(\"No location\");
        }
        $token = getToken($request);

",
        block: "        $contact = [];
        $details = [
            'amount' => (string) $order->total,
            'currency' => strtoupper($order->currency),
        ];
        if ($order->firstName || $order->lastName) {
            $contact['given'] = $order->firstName;
            $contact['family'] = $order->lastName;
        }
        if ($order->email) {
            $contact['email'] = $order->email;
        }
        if ($order->phone) {
            $contact['phone'] = $order->phone;
        }
        if ($order->city) {
            $contact['city'] = $order->city;
        }
",
        call: "        $details = $this->buildDetails($order);
",
        after: "
        return respond($location, $token, $details);
    }
}
",
        helper: "    private function buildDetails($order)
    {
",
        helper_end: "        return $details;
    }
",
    },
    Case {
        language: Ruby,
        before: "class Shop
  def setup(config)
    @config = config
  end

",
        head: "  def checkout(order, request)
    account = order.shop.account
    location = account.location_id
    unless location
      raise ArgumentError, \"No location\"
    end
    token = get_token(request)

",
        block: "    contact = {}
    details = {
      amount: order.total.to_s,
      currency: order.currency.upcase,
    }
    if order.first_name || order.last_name
      contact[:given] = order.first_name
      contact[:family] = order.last_name
    end
    if order.email
      contact[:email] = order.email
    end
    if order.phone
      contact[:phone] = order.phone
    end
    if order.city
      contact[:city] = order.city
    end
",
        call: "    details = build_details(order)
",
        after: "
    respond(location, token, details)
  end
end
",
        helper: "  def build_details(order)
",
        helper_end: "    details
  end
",
    },
    Case {
        language: C,
        before: "#include \"shop.h\"

void shop_setup(struct shop *shop, struct config *config)
{
    shop->config = config;
}

",
        head: "int shop_checkout(struct order *order, struct request *request)
{
    struct account *account = order->shop->account;
    const char *location = account->location_id;
    if (!location) {
        return -1;
    }
    const char *token = get_token(request);

",
        block: "    struct contact contact = {0};
    struct details details = {
        .amount = order->total,
        .currency = order->currency,
    };
    if (order->first_name || order->last_name) {
        contact.given = order->first_name;
        contact.family = order->last_name;
    }
    if (order->email) {
        contact.email = order->email;
    }
    if (order->phone) {
        contact.phone = order->phone;
    }
    if (order->city) {
        contact.city = order->city;
    }
",
        call: "    struct details details = build_details(order);
",
        after: "
    return respond(location, token, &details);
}
",
        helper: "static struct details build_details(struct order *order)
{
",
        helper_end: "    return details;
}
",
    },
    Case {
        language: Cpp,
        before: "class Shop {
public:
    void setup(Config config)
    {
        config_ = config;
    }

",
        head: "    int checkout(const Order &order, const Request &request)
    {
        auto account = order.shop.account;
        auto location = account.locationId;
        if (location.empty()) {
            throw std::runtime_error(\"No location\");
        }
        auto token = getToken(request);

",
        block: "        Contact contact;
        Details details{
            order.total,
            order.currency,
        };
        if (!order.firstName.empty() || !order.lastName.empty()) {
            contact.given = order.firstName;
            contact.family = order.lastName;
        }
        if (!order.email.empty()) {
            contact.email = order.email;
        }
        if (!order.phone.empty()) {
            contact.phone = order.phone;
        }
        if (!order.city.empty()) {
            contact.city = order.city;
        }
",
        call: "        auto details = buildDetails(order);
",
        after: "
        return respond(location, token, details);
    }
};
",
        helper: "    Details buildDetails(const Order &order)
    {
",
        helper_end: "        return details;
    }
",
    },
    Case {
        language: Java,
        before: "class Shop {
    void setup(Config config) {
        this.config = config;
    }

",
        head: "    Response checkout(Order order, Request request) {
        Account account = order.shop.account;
        String location = account.locationId;
        if (location == null) {
            throw new IllegalStateException(\"No location\");
        }
        String token = getToken(request);

",
        block: "        Contact contact = new Contact();
        Details details = new Details(
            order.total,
            order.currency.toUpperCase(),
            contact);
        if (order.firstName != null || order.lastName != null) {
            contact.given = order.firstName;
            contact.family = order.lastName;
        }
        if (order.email != null) {
            contact.email = order.email;
        }
        if (order.phone != null) {
            contact.phone = order.phone;
        }
        if (order.city != null) {
            contact.city = order.city;
        }
",
        call: "        Details details = buildDetails(order);
",
        after: "
        return respond(location, token, details);
    }
}
",
        helper: "    private Details buildDetails(Order order) {
",
        helper_end: "        return details;
    }
",
    },
    Case {
        language: CSharp,
        before: "class Shop
{
    void Setup(Config config)
    {
        this.config = config;
    }

",
        head: "    Response Checkout(Order order, Request request)
    {
        var account = order.Shop.Account;
        var location = account.LocationId;
        if (location == null)
        {
            throw new InvalidOperationException(\"No location\");
        }
        var token = GetToken(request);

",
        block: "        var contact = new Contact();
        var details = new Details(
            order.Total,
            order.Currency.ToUpper(),
            contact);
        if (order.FirstName != null || order.LastName != null)
        {
            contact.Given = order.FirstName;
            contact.Family = order.LastName;
        }
        if (order.Email != null)
        {
            contact.Email = order.Email;
        }
        if (order.Phone != null)
        {
            contact.Phone = order.Phone;
        }
        if (order.City != null)
        {
            contact.City = order.City;
        }
",
        call: "        var details = BuildDetails(order);
",
        after: "
        return Respond(location, token, details);
    }
}
",
        helper: "    private Details BuildDetails(Order order)
    {
",
        helper_end: "        return details;
    }
",
    },
    Case {
        language: Swift,
        before: "class Shop {
    func setup(config: Config) {
        self.config = config
    }

",
        head: "    func checkout(order: Order, request: Request) throws -> Response {
        let account = order.shop.account
        guard let location = account.locationId else {
            throw ShopError.noLocation
        }
        let token = getToken(request)
        let total = order.total

",
        block: "        var contact = Contact()
        let details = Details(
            amount: String(order.total),
            currency: order.currency.uppercased()
        )
        if order.firstName != nil || order.lastName != nil {
            contact.given = order.firstName
            contact.family = order.lastName
        }
        if let email = order.email {
            contact.email = email
        }
        if let phone = order.phone {
            contact.phone = phone
        }
        if let city = order.city {
            contact.city = city
        }
",
        call: "        let details = buildDetails(order: order)
",
        after: "
        return respond(location, token, total, details)
    }
}
",
        helper: "    private func buildDetails(order: Order) -> Details {
",
        helper_end: "        return details
    }
",
    },
    Case {
        language: Kotlin,
        before: "class Shop {
    fun setup(config: Config) {
        this.config = config
    }

",
        head: "    fun checkout(order: Order, request: Request): Response {
        val account = order.shop.account
        val location = account.locationId
        if (location == null) {
            throw IllegalStateException(\"No location\")
        }
        val token = getToken(request)

",
        block: "        val contact = Contact()
        val details = Details(
            amount = order.total.toString(),
            currency = order.currency.uppercase(),
        )
        if (order.firstName != null || order.lastName != null) {
            contact.given = order.firstName
            contact.family = order.lastName
        }
        if (order.email != null) {
            contact.email = order.email
        }
        if (order.phone != null) {
            contact.phone = order.phone
        }
        if (order.city != null) {
            contact.city = order.city
        }
",
        call: "        val details = buildDetails(order)
",
        after: "
        return respond(location, token, details)
    }
}
",
        helper: "    private fun buildDetails(order: Order): Details {
",
        helper_end: "        return details
    }
",
    },
];

/// The difftastic search, and one so short that the plain token diff takes over.
const SEARCHES: [(Limits, MatchedBy); 2] = [
    (
        Limits {
            bytes: 500_000,
            steps: 1_000_000,
            depth: 500,
        },
        MatchedBy::Difftastic,
    ),
    (
        Limits {
            bytes: 500_000,
            steps: 1,
            depth: 500,
        },
        MatchedBy::PlainTokens(GaveUp::TooManySteps),
    ),
];

const WIDTHS: [u16; 2] = [40, 160];

/// The diff at each width by each matcher. Also checks that the matches are sound
/// once the new step and the move finder have run.
#[track_caller]
fn diffs(language: Language, old: &str, new: &str) -> Vec<Diff> {
    let mut found = vec![];
    for (limits, by) in SEARCHES {
        let layouts = [old, new].map(|text| lay_out(text, language, 320));
        let [a, b] = layouts.each_ref().map(|layout| &layout.source);
        let plugin = language.plugin().unwrap();
        assert!(!plugin.declarations(a).is_empty(), "{language:?}");
        let mut matches = match_sources(language, limits, a, b).matches;
        let pinned = keep_paired(plugin, a, b, &mut matches);
        let moved = moves::find_around(plugin, a, b, &mut matches, &pinned);
        assert_eq!(matches.check_with_moves(a, b, &moved), Ok(()));

        let options = Options {
            limits,
            ..Options::default()
        };
        let pair = Pair::new(old, new, Some(language), options);
        for width in WIDTHS {
            let diff = pair.at(width);
            assert!(diff.as_written.is_none(), "at {width} in {language:?}");
            assert_eq!(diff.matched_by, Some(by), "at {width} in {language:?}");
            assert!(!diff.formatting_only && !diff.used_safety_net);
            found.push(diff);
        }
    }
    found
}

/// Each row as the first lines of its two cells, with `*` for a change and `>` for a
/// move, and the text with `[ ]` round what changed.
fn show(diff: &Diff) -> Vec<String> {
    let cell = |cell: &Option<Cell>| {
        let Some(cell) = cell else {
            return "     ".to_string();
        };
        let line = cell.lines.map_or(0, |lines| lines.first);
        let sign = match (cell.moved, cell.changed) {
            (Some(_), _) => '>',
            (None, true) => '*',
            (None, false) => ' ',
        };
        format!("{line:>4}{sign}")
    };
    let text = |cell: &Option<Cell>| cell.as_ref().map_or(String::new(), with_changes);
    let rows = diff.rows.iter();
    rows.map(|row| {
        let shown = if row.new.is_some() {
            text(&row.new)
        } else {
            text(&row.old)
        };
        format!("{}{} {}", cell(&row.old), cell(&row.new), shown.trim())
    })
    .collect()
}

fn with_changes(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for token in cell.tokens.iter().rev() {
        if matches!(token.mark, Mark::Added | Mark::Removed) {
            text.insert(token.range.end, ']');
            text.insert(token.range.start, '[');
        }
    }
    text.replace("][", "").replace("] [", " ")
}

/// The rows that hold this old line and this new one, with neither marked.
#[track_caller]
fn assert_context(diff: &Diff, old: usize, new: usize) {
    let rows = diff.rows.iter().filter(|row| {
        let line =
            |cell: &Option<Cell>| cell.as_ref().and_then(|cell| cell.lines).map(|it| it.first);
        line(&row.old) == Some(old) || line(&row.new) == Some(new)
    });
    for row in rows {
        let (Some(a), Some(b)) = (&row.old, &row.new) else {
            panic!("old {old} and new {new} are apart:\n{:#?}", show(diff));
        };
        let lines = (a.lines.map(|it| it.first), b.lines.map(|it| it.first));
        assert_eq!(lines, (Some(old), Some(new)), "{:#?}", show(diff));
        assert!(!a.changed && !b.changed, "{:#?}", show(diff));
    }
}

/// The new cells of a line: all on rows of their own, and all marked.
#[track_caller]
fn assert_added(diff: &Diff, new: usize) {
    let rows = diff.rows.iter().filter(|row| {
        let cell = row.new.as_ref().and_then(|cell| cell.lines);
        cell.is_some_and(|lines| lines.first == new)
    });
    let rows: Vec<_> = rows.collect();
    assert!(!rows.is_empty());
    for row in rows {
        assert!(row.old.is_none(), "{:#?}", show(diff));
        let cell = row.new.as_ref().unwrap();
        assert!(cell.changed && cell.moved.is_none(), "{:#?}", show(diff));
    }
}

/// The first lines of the cells that moved, old and new.
fn moved(diff: &Diff) -> [Vec<usize>; 2] {
    let lines = |cells: Vec<Option<&Cell>>| {
        let cells = cells.into_iter().flatten();
        let cells = cells.filter(|cell| cell.moved.is_some());
        let mut lines: Vec<usize> = cells.filter_map(|cell| Some(cell.lines?.first)).collect();
        lines.dedup();
        lines
    };
    [
        lines(diff.rows.iter().map(|row| row.old.as_ref()).collect()),
        lines(diff.rows.iter().map(|row| row.new.as_ref()).collect()),
    ]
}

/// The line (from 1) of the first line of the text that holds this.
#[track_caller]
fn line_of(text: &str, needle: &str) -> usize {
    let at = text.lines().position(|line| line.contains(needle));
    at.unwrap_or_else(|| panic!("no {needle:?} in\n{text}")) + 1
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap().trim()
}

/// The old method is the new one, the helper is new, and the code it took moved.
#[track_caller]
fn assert_stays_paired(language: Language) {
    let case = CASES.iter().find(|case| case.language == language).unwrap();
    let [old, new] = case.texts();
    let signature = first_line(case.head);
    let (a, b) = (line_of(&old, signature), line_of(&new, signature));
    let head = case.head.lines().filter(|line| !line.trim().is_empty());
    for diff in diffs(language, &old, &new) {
        for step in 0..head.clone().count() {
            assert_context(&diff, a + step, b + step);
        }
        assert_added(&diff, line_of(&new, first_line(case.helper)));
        let [from, to] = moved(&diff);
        let block = first_line(case.block);
        let lines = (line_of(&old, block), line_of(&new, block));
        assert!(from.contains(&lines.0), "{:#?}", show(&diff));
        assert!(to.contains(&lines.1), "{:#?}", show(&diff));
    }
}

#[test]
fn a_go_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Go);
}

#[test]
fn a_php_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Php);
}

#[test]
fn a_ruby_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Ruby);
}

#[test]
fn a_c_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(C);
}

#[test]
fn a_cpp_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Cpp);
}

#[test]
fn a_java_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Java);
}

#[test]
fn a_csharp_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(CSharp);
}

#[test]
fn a_swift_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Swift);
}

#[test]
fn a_kotlin_method_stays_paired_when_a_helper_goes_in_above_it() {
    assert_stays_paired(Kotlin);
}
