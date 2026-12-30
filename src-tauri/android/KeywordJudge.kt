package net.e_xode.drover

private const val LEAST_CONFIDENCE = 0.5
private const val STEADY_READS = 6

private const val COMMON =
  "le la les un une des de du je tu il elle on nous vous mais ma mon me et est à au en c'est ça qui que pas plus oui non merci bon alors donc très bien"

private val ALIKE = mapOf(
  "ok majordome" to "major majorité majeur maman maison dors adore d'abord jolie homme bonhomme",
  "ok capitaine" to "capitale capital cap copine peine quinzaine habite occupe"
)

private val WORD = Regex("\"conf\"\\s*:\\s*([0-9.]+)[^}]*?\"word\"\\s*:\\s*\"([^\"]*)\"")
private val PARTIAL = Regex("\"partial\"\\s*:\\s*\"([^\"]*)\"")

internal class KeywordJudge(keyword: String) {
  private val wanted = keyword.lowercase().split(" ").filter { it.isNotBlank() }
  private val phrase = wanted.joinToString(" ")
  private var last = ""
  private var steady = 0

  fun grammar(): String =
    (listOf(phrase) + wanted + decoys() + "[unk]").distinct().joinToString(",", "[", "]") { "\"$it\"" }

  private fun decoys(): List<String> = "$COMMON ${ALIKE[phrase].orEmpty()}".split(" ").filter { it.isNotBlank() }

  fun settled(result: String): Boolean {
    steady = 0
    last = ""
    val words = WORD.findAll(result).map { it.groupValues[2] to (it.groupValues[1].toDoubleOrNull() ?: 0.0) }.toList()
    val end = words.takeLast(wanted.size)
    return end.map { it.first } == wanted && end.all { it.second >= LEAST_CONFIDENCE }
  }

  fun soFar(partial: String): Boolean {
    val text = PARTIAL.find(partial)?.groupValues?.get(1).orEmpty()
    steady = if (text == last) steady + 1 else 0
    last = text
    return steady >= STEADY_READS && text.split(" ").takeLast(wanted.size) == wanted
  }
}
