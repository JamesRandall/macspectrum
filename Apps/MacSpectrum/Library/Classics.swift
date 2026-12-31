import Foundation

/// Twenty-five to look for in the loft. It's a guide, not a shop: each
/// lights up when the user's own copy of it is in the library.
struct Classic: Identifiable, Hashable {
    let title: String, year: Int, publisher: String
    /// The kind of machine it was for.
    let machine: String
    let genre: String, blurb: String
    let hue: Double
    var id: String { title }

    static func matching(title: String) -> Classic? {
        let plain = { (s: String) in s.lowercased().replacingOccurrences(of: #"\((side|disc|disk|tape|part).*"#, with: "", options: .regularExpression).replacingOccurrences(of: "^(the|a) ", with: "", options: .regularExpression).filter { $0.isLetter || $0.isNumber || $0 == "+" } }
        let t = plain(title)
        return all.first { plain($0.title) == t }
    }

    private static let zx = "Spectrum", eighty = "ZX81", ql = "QL"
    static let all: [Classic] = [
        .init(title: "Manic Miner", year: 1983, publisher: "Bug-Byte", machine: zx, genre: "Platform", blurb: "Matthew Smith’s twenty caverns, each with its own idea of unfairness, and the air always running out.", hue: 0.02),
        .init(title: "Jet Set Willy", year: 1984, publisher: "Software Projects", machine: zx, genre: "Platform", blurb: "Willy’s rich, his mansion’s a mess, and the housekeeper won’t let him to bed until it’s tidy.", hue: 0.6),
        .init(title: "Knight Lore", year: 1984, publisher: "Ultimate", machine: zx, genre: "Arcade adventure", blurb: "The castle in three dimensions that every other company spent two years catching up with.", hue: 0.13),
        .init(title: "Sabre Wulf", year: 1984, publisher: "Ultimate", machine: zx, genre: "Maze", blurb: "Sabreman’s first outing: 256 screens of jungle, and orchids it’s wise to know by colour.", hue: 0.33),
        .init(title: "Atic Atac", year: 1983, publisher: "Ultimate", machine: zx, genre: "Maze", blurb: "Find three pieces of the key to the front door. Your health is a roast chicken.", hue: 0.08),
        .init(title: "Jetpac", year: 1983, publisher: "Ultimate", machine: zx, genre: "Shoot ’em up", blurb: "Build a rocket, fill it up, go. It fits in 16K with room for charm.", hue: 0.55),
        .init(title: "Elite", year: 1985, publisher: "Firebird", machine: zx, genre: "Space trading", blurb: "Eight galaxies to trade and fight in, once you’ve learnt to dock.", hue: 0.68),
        .init(title: "The Hobbit", year: 1982, publisher: "Melbourne House", machine: zx, genre: "Adventure", blurb: "Pictures, a parser that took whole sentences, and Thorin, who sits down and starts singing about gold.", hue: 0.28),
        .init(title: "Lords of Midnight", year: 1984, publisher: "Beyond", machine: zx, genre: "Strategy", blurb: "Mike Singleton’s war in the snow: thousands of views of a land you can walk right across.", hue: 0.58),
        .init(title: "Skool Daze", year: 1984, publisher: "Microsphere", machine: zx, genre: "Comedy", blurb: "Eric has to steal his report from the headmaster’s safe. The timetable goes on around him.", hue: 0.5),
        .init(title: "Head Over Heels", year: 1987, publisher: "Ocean", machine: zx, genre: "Arcade adventure", blurb: "Two creatures, each with half of what’s needed, by Jon Ritman and Bernie Drummond.", hue: 0.86),
        .init(title: "3D Deathchase", year: 1983, publisher: "Micromega", machine: zx, genre: "Shoot ’em up", blurb: "Motorbikes flat out through a forest. The trees win.", hue: 0.36),
        .init(title: "Ant Attack", year: 1983, publisher: "Quicksilva", machine: zx, genre: "Action", blurb: "Sandy White’s walled city of Antescher, solid from every side, and full of ants.", hue: 0.11),
        .init(title: "The Great Escape", year: 1986, publisher: "Ocean", machine: zx, genre: "Adventure", blurb: "A prison camp that goes about its day whether you join in or not.", hue: 0.24),
        .init(title: "Chuckie Egg", year: 1983, publisher: "A&F", machine: zx, genre: "Platform", blurb: "Ladders, lifts, a dozen eggs, and one very large caged duck.", hue: 0.15),
        .init(title: "Horace Goes Skiing", year: 1982, publisher: "Sinclair and Psion", machine: zx, genre: "Arcade", blurb: "First cross the road to hire the skis. Many a Spectrum came with it in the box.", hue: 0.53),
        .init(title: "Chase H.Q.", year: 1989, publisher: "Ocean", machine: zx, genre: "Driving", blurb: "Ram the suspect off the road, with speech, at a speed that seems impossible.", hue: 0.0),
        .init(title: "R-Type", year: 1988, publisher: "Electric Dreams", machine: zx, genre: "Shoot ’em up", blurb: "The Bydo Empire in Bob Pape’s conversion, which still surprises people.", hue: 0.75),
        .init(title: "Exolon", year: 1987, publisher: "Hewson", machine: zx, genre: "Run and gun", blurb: "Raffaele Cecco’s exoskeleton, in more colours than the machine’s supposed to manage.", hue: 0.82),
        .init(title: "Rebelstar", year: 1986, publisher: "Firebird", machine: zx, genre: "Strategy", blurb: "Julian Gollop’s raiders, one careful turn at a time. X-COM starts here.", hue: 0.64),
        .init(title: "3D Monster Maze", year: 1982, publisher: "J. K. Greye", machine: eighty, genre: "Maze", blurb: "“REX LIES IN WAIT.” In sixteen kilobytes and no colour at all, still frightening.", hue: 0.0),
        .init(title: "Mazogs", year: 1982, publisher: "Bug-Byte", machine: eighty, genre: "Maze", blurb: "Big sprites on a machine that hasn’t any, and a treasure to be carried out again.", hue: 0.3),
        .init(title: "1K ZX Chess", year: 1982, publisher: "Artic", machine: eighty, genre: "Chess", blurb: "David Horne’s chess, against a computer opponent, in the memory of this sentence and a few more.", hue: 0.1),
        .init(title: "Psion Chess", year: 1984, publisher: "Psion", machine: ql, genre: "Chess", blurb: "A board in three dimensions and a world champion’s programming. The QL’s finest argument.", hue: 0.62),
        .init(title: "The Pawn", year: 1985, publisher: "Sinclair Research", machine: ql, genre: "Adventure", blurb: "Magnetic Scrolls began on the QL, with a wristband that won’t come off.", hue: 0.42),
    ]
}
