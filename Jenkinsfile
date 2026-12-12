pipeline {
    agent any

    options {
        timestamps()
        disableConcurrentBuilds()
    }

    environment {
        CARGO_REGISTRY_TOKEN = credentials('crates-io-token')
        CARGO_TERM_COLOR = 'always'
    }

    stages {
        stage('Checkout') {
            steps {
                checkout scm
            }
        }

        stage('Metadata') {
            steps {
                script {
                    env.CRATE_NAME = sh(script: "awk -F '\"' '/^name *=/{print \$2; exit}' Cargo.toml", returnStdout: true).trim()
                    env.CRATE_VERSION = sh(script: "awk -F '\"' '/^version *=/{print \$2; exit}' Cargo.toml", returnStdout: true).trim()
                    echo "crate=${env.CRATE_NAME} version=${env.CRATE_VERSION}"
                }
            }
        }

        stage('Check') {
            steps {
                sh 'cargo fmt --all -- --check'
                sh 'cargo check --all-targets --all-features'
                sh 'cargo clippy --all-targets --all-features -- -D warnings'
                sh 'cargo build --all-targets --all-features'
                sh 'cargo test --all'
            }
        }

        stage('Package check') {
            when { not { branch 'release' } }
            steps {
                sh 'cargo publish --dry-run'
            }
        }

        stage('Publish and tag') {
            when { branch 'release' }
            steps {
                script {
                    def status = sh(
                        script: "curl -s -o /dev/null -w '%{http_code}' https://crates.io/api/v1/crates/${env.CRATE_NAME}/${env.CRATE_VERSION}",
                        returnStdout: true
                    ).trim()
                    if (status == '200') {
                        echo "v${env.CRATE_VERSION} already published, skipping release."
                    } else {
                        sh 'cargo publish'
                        sshagent(['git-ssh-key']) {
                            sh "git tag v${env.CRATE_VERSION}"
                            sh "git push origin v${env.CRATE_VERSION}"
                        }
                    }
                }
            }
        }
    }

    post {
        success {
            echo "Done: ${env.CRATE_NAME} ${env.CRATE_VERSION}"
        }
        failure {
            echo "Pipeline failed for ${env.CRATE_NAME} ${env.CRATE_VERSION}"
        }
    }
}
