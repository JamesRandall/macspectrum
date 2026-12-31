import Foundation

// Whether a number out of JSON is a true or a false, as the Mac asks it: by the same names.

public func CFBooleanGetTypeID() -> Int { 1 }
public func CFGetTypeID(_ n: NSNumber) -> Int { String(cString: n.objCType) == "c" ? 1 : 0 }
