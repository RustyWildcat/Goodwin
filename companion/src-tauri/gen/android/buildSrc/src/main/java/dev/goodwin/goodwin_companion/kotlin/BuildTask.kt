import java.io.File
import javax.inject.Inject
import org.gradle.api.DefaultTask
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations

abstract class BuildTask : DefaultTask() {
    @get:Inject abstract val execOperations: ExecOperations
    @get:Input var rootDirRel: String? = null
    @get:Input var projectDir: String? = null
    @get:Input var target: String? = null
    @get:Input var release: Boolean? = null

    @TaskAction
    fun assemble() {
        execOperations.exec {
            workingDir(File(requireNotNull(projectDir), requireNotNull(rootDirRel)))
            commandLine("node", "../node_modules/@tauri-apps/cli/tauri.js", "android", "android-studio-script",
                "--target", requireNotNull(target))
            if (release == true) args("--release")
        }.assertNormalExitValue()
    }
}
